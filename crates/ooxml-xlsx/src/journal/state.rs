//! Cell state equality (ADR-0024 §4.4): what "back in its snapshot state"
//! compares, on C8's typed reads (`cell_state.rs`) where they are
//! equivalent. Three raw reads remain (C8 follow-ups): the plain text of a
//! string item, `cm`/`vm`, and a value's literal.

use std::collections::{BTreeMap, HashMap, HashSet};

use ooxml_core::{QName, RawItem, RawNode};

use crate::cell_state::{FormulaState, RichRun, StringState};
use crate::formula::translate::translate;
use crate::error::Result;
use crate::reference::CellIndex;
use crate::workbook::{REL_SHARED_STRINGS, Workbook};

/// Order-insensitive attributes, element children in order, text;
/// whitespace-only text between elements dropped; spans and dirty flags ignored.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tree {
    El {
        name: String,
        attrs: BTreeMap<String, String>,
        children: Vec<Tree>,
    },
    Text(String),
}

pub fn tree(node: &RawNode) -> Tree {
    let attrs = node
        .attrs()
        .iter()
        .map(|a| {
            let n = a.name();
            let key = if n.ns().is_empty() {
                n.local().to_owned()
            } else {
                format!("{{{}}}{}", n.ns(), n.local())
            };
            (key, a.value().to_owned())
        })
        .collect();
    let has_elements = node.elements().next().is_some();
    let children = node
        .children()
        .iter()
        .filter_map(|c| match c {
            RawItem::Element(e) => Some(tree(e)),
            RawItem::Text(t) if has_elements && t.is_whitespace() => None,
            RawItem::Text(t) => Some(Tree::Text(t.value().to_owned())),
            RawItem::Markup(_) => None,
        })
        .collect();
    let n = node.name();
    let name = if n.ns().is_empty() {
        n.local().to_owned()
    } else {
        format!("{{{}}}{}", n.ns(), n.local())
    };
    Tree::El {
        name,
        attrs,
        children,
    }
}

pub(super) type StyleSeed = (usize, CellIndex, u64);

pub struct StyleSeedCandidate {
    pub(super) seed: StyleSeed,
    pub(super) base: Option<u32>,
    pub(super) current: Option<u32>,
}

/// Index classes belong to one styles document. Growth invalidates all
/// classes: a previously omitted section can be materialized, changing an
/// old index's resolved meaning. The Journal resets this cache when it
/// replaces the shadow or exits a save that may have compacted its styles.
#[derive(Default)]
pub struct StyleComparison {
    growth: Option<[u32; 9]>,
    registry_revision: u64,
    by_index: HashMap<u32, Option<usize>>,
    classes: HashMap<CalcCellXf, usize>,
    different_pairs: HashSet<(u32, u32)>,
    components: [StyleClasses<Tree>; 3],
    parents: StyleClasses<CalcXf>,
    #[cfg(any(test, feature = "test-support"))]
    resolutions: usize,
}

impl StyleComparison {
    pub fn reset(&mut self) {
        #[cfg(any(test, feature = "test-support"))]
        let resolutions = self.resolutions;
        *self = Self::default();
        #[cfg(any(test, feature = "test-support"))]
        {
            self.resolutions = resolutions;
        }
    }

    pub fn append_changed_seeds(
        &mut self,
        wb: &Workbook,
        candidates: Vec<StyleSeedCandidate>,
        seeds: &mut Vec<StyleSeed>,
    ) {
        let growth = wb.cached_style_growth_mark();
        let registry_revision = wb.style_registry_revision;
        if self.growth != growth || self.registry_revision != registry_revision {
            self.reset();
            self.growth = growth;
            self.registry_revision = registry_revision;
        }

        let mut candidates = candidates.into_iter().peekable();
        // On a warm read there is no need to locate or parse styles.xml.
        while let Some(candidate) = candidates.peek() {
            let changed = match (candidate.base, candidate.current) {
                (Some(a), Some(b)) if a != b => {
                    if self.different_pairs.contains(&(a.min(b), a.max(b))) {
                        true
                    } else {
                        let Some((a, b)) = self.by_index.get(&a).zip(self.by_index.get(&b)) else {
                            break;
                        };
                        a.is_none() || a != b
                    }
                }
                (a, b) => a != b,
            };
            if changed {
                seeds.push(candidate.seed);
            }
            candidates.next();
        }
        if candidates.peek().is_none() {
            return;
        }

        let part = wb.registries.styles.as_ref().map(|styles| styles.part.clone())
            .or_else(|| crate::registry::styles::styles_part(wb).ok().flatten());
        let parsed = part.as_deref().and_then(|part| wb.pkg.parsed_part(part));
        let cold = if parsed.is_none() {
            part.as_deref().and_then(|part| wb.pkg.parse_part(part).ok())
        } else {
            None
        };
        let lookup = parsed.or(cold.as_ref()).and_then(|doc| StyleLookup::new(doc.root()));
        for candidate in candidates {
            let changed = match (candidate.base, candidate.current) {
                (Some(a), Some(b)) if a != b => {
                    let pair = (a.min(b), a.max(b));
                    if self.different_pairs.contains(&pair) {
                        true
                    } else if lookup.as_ref().is_some_and(|styles| styles.components_differ(a, b)) {
                        self.different_pairs.insert(pair);
                        true
                    } else {
                        let a = self.class(lookup.as_ref(), a);
                        let b = self.class(lookup.as_ref(), b);
                        a.is_none() || a != b
                    }
                }
                (a, b) => a != b,
            };
            if changed {
                seeds.push(candidate.seed);
            }
        }
    }

    pub fn class(&mut self, lookup: Option<&StyleLookup<'_>>, index: u32) -> Option<usize> {
        *self.by_index.entry(index).or_insert_with(|| {
            #[cfg(any(test, feature = "test-support"))]
            {
                self.resolutions += 1;
            }
            let resolved = lookup?.resolve(index, &mut self.components, &mut self.parents)?;
            let next = self.classes.len();
            Some(*self.classes.entry(resolved).or_insert(next))
        })
    }
}

#[derive(PartialEq, Eq, Hash)]
enum CalcNumberFormat {
    Builtin(u32),
    Custom(String),
}

#[derive(PartialEq, Eq, Hash)]
pub struct CalcXf {
    value: Tree,
    number_format: CalcNumberFormat,
    components: [Option<usize>; 3],
}

#[derive(PartialEq, Eq, Hash)]
pub struct CalcCellXf {
    cell: CalcXf,
    named_xf: Option<usize>,
    name: Option<String>,
}

/// Intern repeated font, fill, border and named-XF values within the same
/// styles version. The numeric class represents resolved content, not an
/// input table index.
struct StyleClasses<T> {
    by_index: HashMap<u32, Option<usize>>,
    classes: HashMap<T, usize>,
}

impl<T> Default for StyleClasses<T> {
    fn default() -> Self {
        Self { by_index: HashMap::new(), classes: HashMap::new() }
    }
}

impl<T: Eq + std::hash::Hash> StyleClasses<T> {
    fn get_or_resolve(&mut self, index: u32, resolve: impl FnOnce() -> Option<T>) -> Option<usize> {
        *self.by_index.entry(index).or_insert_with(|| {
            let resolved = resolve()?;
            let next = self.classes.len();
            Some(*self.classes.entry(resolved).or_insert(next))
        })
    }
}

pub struct StyleLookup<'a> {
    cells: Option<Vec<&'a RawNode>>,
    parents: Option<Vec<&'a RawNode>>,
    components: [Option<Vec<&'a RawNode>>; 3],
    custom_formats: HashMap<u32, Option<&'a str>>,
    names: HashMap<u32, Option<&'a str>>,
}

impl<'a> StyleLookup<'a> {
    pub fn new(root: &'a RawNode) -> Option<Self> {
        let alternate = ooxml_core::name::MC_ALTERNATE_CONTENT;
        if root.elements().any(|node| node.is(alternate)) {
            return None;
        }
        // Keep child order exactly as in the original index resolution.
        let section = |local| {
            let entries = root.elements().find(|node| node.is(QName::new(crate::SML_NS, local)))
                .map(|node| node.elements().collect::<Vec<_>>());
            (!entries.as_ref().is_some_and(|items| items.iter().any(|node| node.is(alternate))))
                .then_some(entries)
        };
        let custom_formats = section("numFmts")?.into_iter().flatten().filter_map(|node| {
            let id = style_id(node, "numFmtId")?;
            Some((id, node.attr(QName::new("", "formatCode"))))
        }).collect();
        let mut names = HashMap::new();
        for node in section("cellStyles")?.into_iter().flatten() {
            if let Some(id) = style_id(node, "xfId") {
                names.entry(id).or_insert_with(|| node.attr(QName::new("", "name")));
            }
        }
        Some(Self {
            cells: section("cellXfs")?,
            parents: section("cellStyleXfs")?,
            components: [section("fonts")?, section("fills")?, section("borders")?],
            custom_formats,
            names,
        })
    }

    fn entry(entries: &Option<Vec<&'a RawNode>>, index: u32) -> Option<Option<&'a RawNode>> {
        match entries {
            Some(entries) => entries.get(index as usize).copied().map(Some),
            None => (index == 0).then_some(None),
        }
    }

    /// A difference in the resolved component structure suffices to
    /// reject equality, without owning or interning the complete XF.
    fn components_differ(&self, a: u32, b: u32) -> bool {
        let (Some(a), Some(b)) = (Self::entry(&self.cells, a).flatten(), Self::entry(&self.cells, b).flatten()) else {
            return false;
        };
        self.components.iter().zip(["fontId", "fillId", "borderId"]).any(|(entries, attr)| {
            let Some((a, b)) = style_id(a, attr).zip(style_id(b, attr)) else {
                return false;
            };
            if a == b {
                return false;
            }
            match (Self::entry(entries, a), Self::entry(entries, b)) {
                (Some(Some(a)), Some(Some(b))) => component_elements_differ(a, b),
                (Some(Some(_)), Some(None)) | (Some(None), Some(Some(_))) => true,
                _ => false,
            }
        })
    }

    fn resolve_xf(
        &self,
        xf: &RawNode,
        cell: bool,
        cache: &mut [StyleClasses<Tree>; 3],
    ) -> Option<CalcXf> {
        let mut value = tree(xf);
        let Tree::El { attrs, .. } = &mut value else {
            return None;
        };
        let num = style_id(xf, "numFmtId")?;
        let number_format = match self.custom_formats.get(&num) {
            Some(code) => CalcNumberFormat::Custom(code.as_ref()?.to_string()),
            None if num < 164 => CalcNumberFormat::Builtin(num),
            None => return None,
        };
        attrs.remove("numFmtId");
        if cell {
            attrs.remove("xfId");
        }
        let mut components = [None, None, None];
        for (((out, entries), classes), attr) in components.iter_mut().zip(&self.components)
            .zip(cache)
            .zip(["fontId", "fillId", "borderId"])
        {
            let index = style_id(xf, attr)?;
            if let Some(node) = Self::entry(entries, index)? {
                *out = classes.get_or_resolve(index, || Some(tree(node)));
            }
            attrs.remove(attr);
        }
        Some(CalcXf { value, number_format, components })
    }

    fn resolve(
        &self,
        index: u32,
        components: &mut [StyleClasses<Tree>; 3],
        parents: &mut StyleClasses<CalcXf>,
    ) -> Option<CalcCellXf> {
        let xf = Self::entry(&self.cells, index)??;
        let parent = style_id(xf, "xfId")?;
        let named_xf = match Self::entry(&self.parents, parent)? {
            Some(xf) => Some(parents.get_or_resolve(parent, || self.resolve_xf(xf, false, components))?),
            None => None,
        };
        let name = self.names.get(&parent).copied().flatten().map(str::to_owned);
        Some(CalcCellXf { cell: self.resolve_xf(xf, true, components)?, named_xf, name })
    }
}

/// A conservative comparison of the element and attribute portion of
/// `Tree`. Text (including meaningful whitespace) is left to the full
/// resolved comparison. Prefixes and attribute order are immaterial.
pub fn component_elements_differ(a: &RawNode, b: &RawNode) -> bool {
    if a.name().ns() != b.name().ns()
        || a.name().local() != b.name().local()
        || component_attributes_differ(a, b)
        || component_attributes_differ(b, a)
    {
        return true;
    }
    let mut left = a.elements();
    let mut right = b.elements();
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) if !component_elements_differ(a, b) => {}
            (None, None) => return false,
            _ => return true,
        }
    }
}

fn component_attributes_differ(a: &RawNode, b: &RawNode) -> bool {
    fn last_value<'a>(node: &'a RawNode, ns: &str, local: &str) -> Option<&'a str> {
        node.attrs().iter().rev().find(|attr| {
            attr.name().ns() == ns && attr.name().local() == local
        }).map(ooxml_core::RawAttr::value)
    }

    a.attrs().iter().any(|attr| {
        let name = attr.name();
        last_value(a, name.ns(), name.local()) != last_value(b, name.ns(), name.local())
    })
}

fn style_id(node: &RawNode, name: &'static str) -> Option<u32> {
    node.attr(QName::new("", name)).map_or(Some(0), |value| value.trim().parse().ok())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellState {
    pub(crate) present: bool,
    /// Missing `s` = 0.
    pub(crate) s: u32,
    pub(crate) content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// Also every missing cell (§4.4).
    Empty,
    /// `t` (or `"n"`) and the literal `v` text. Also a shared string whose
    /// item C8 cannot read (same index, same item: `sst` is append-only).
    Value { t: String, v: String },
    /// A string cell (`t="s"` or `t="inlineStr"`): the text of its item as
    /// written, plus C8's runs and phonetics. Shared and inline strings of
    /// equal text are different states.
    Str {
        inline: bool,
        text: String,
        string: StringState,
    },
    /// C8's typed `f` (every attribute, the text) and `cm`. The cache is not
    /// compared.
    Formula {
        f: FormulaState,
        cm: Option<String>,
    },
}

fn attr<'a>(n: &'a RawNode, name: &'static str) -> Option<&'a str> {
    n.attr(QName::new("", name))
}

fn child<'a>(n: &'a RawNode, local: &str) -> Option<&'a RawNode> {
    n.elements().find(|e| e.name().local() == local)
}

/// The text of a string item (`si` or `is`) as written: its own `t` and
/// those of its runs, phonetic text left out (C8 compares that). C8 gap 1:
/// it has no plain text.
fn item_text(item: &RawNode) -> String {
    let mut out = String::new();
    for e in item.elements() {
        match e.name().local() {
            "t" => out.push_str(&e.text()),
            "r" => {
                for t in e.elements().filter(|t| t.name().local() == "t") {
                    out.push_str(&t.text());
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn style_index(cell: &RawNode) -> u32 {
    attr(cell, "s").and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// The cell state of `node` (`None` = the cell does not exist); `at` names
/// the cell in C8's errors.
pub fn state_of(
    wb: &mut Workbook,
    _sheet: usize,
    at: CellIndex,
    node: Option<&RawNode>,
) -> Result<CellState> {
    let Some(c) = node else {
        return Ok(CellState {
            present: false,
            s: 0,
            content: Content::Empty,
        });
    };
    let s = style_index(c);
    let t = attr(c, "t");
    let content = if let Some(f) = FormulaState::of(c) {
        // C8 gap 2: no `cm`/`vm` read
        Content::Formula {
            f,
            cm: attr(c, "cm").map(str::to_owned),
        }
    } else if t == Some("inlineStr")
        && let Some(is) = child(c, "is")
        && let Ok(Some(string)) = wb.string_state_of(c, at)
    {
        Content::Str {
            inline: true,
            text: item_text(is),
            string,
        }
    } else if let Some(v) = child(c, "v") {
        let text = v.text().into_owned();
        // C8 gap 3: no value read, `v` stays raw
        let raw = || Content::Value {
            t: t.unwrap_or("n").to_owned(),
            v: text.clone(),
        };
        match (t, text.trim().parse::<usize>()) {
            (Some("s"), Ok(i)) => match (wb.string_state_of(c, at), shared_text(wb, i)?) {
                (Ok(Some(string)), Some(text)) => Content::Str {
                    inline: false,
                    text,
                    string,
                },
                // a dangling index, or `sst` behind `mc:AlternateContent`
                _ => raw(),
            },
            _ => raw(),
        }
    } else {
        Content::Empty
    };
    Ok(CellState {
        present: true,
        s,
        content,
    })
}

/// A cell's content as P compares it (ADR-0024 §4.4 "content compared as P
/// compares it", R3's seeds): storage is not a type (shared and inline text,
/// `5` and `5.0`), a shared member's text is expanded from its master, and
/// the group's own attributes (`t`, `si`, and `ref` of a normal or shared
/// formula) are ignored; caches and phonetics are not part of it.
#[derive(Clone, Debug, PartialEq)]
pub enum PContent {
    Empty,
    Number(u64),
    Bool(bool),
    Error(String),
    Str {
        text: String,
        runs: Option<Vec<RichRun>>,
    },
    /// A storage type or a literal P does not model: the raw `t` and `v`.
    Raw(String, String),
    Formula {
        text: String,
        kind: PKind,
        ca: bool,
        aca: bool,
        bx: bool,
        other: Vec<(String, String, String)>,
        cm: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PKind {
    /// `normal` and `shared`: the group is storage.
    Plain,
    Array(String),
    DataTable {
        reference: String,
        dt2d: bool,
        dtr: bool,
        del1: bool,
        del2: bool,
        r1: Option<String>,
        r2: Option<String>,
    },
    Other(String),
}

impl PContent {
    pub fn is_formula(&self) -> bool {
        matches!(self, PContent::Formula { .. })
    }
}

/// `c`'s content as P compares it. `wb`'s census gives a shared member's
/// master (the state the cell is in now, so call it before an op for the
/// snapshot and after it for the current cell).
pub(crate) fn p_content(wb: &Workbook, sheet: usize, at: CellIndex, c: &CellState) -> PContent {
    match &c.content {
        Content::Empty => PContent::Empty,
        Content::Value { t, v } => match t.as_str() {
            "n" => v
                .trim()
                .parse::<f64>()
                .map_or_else(|_| PContent::Raw(t.clone(), v.clone()), |n| PContent::Number(n.to_bits())),
            "b" => match v.trim() {
                "1" | "true" => PContent::Bool(true),
                "0" | "false" => PContent::Bool(false),
                _ => PContent::Raw(t.clone(), v.clone()),
            },
            "e" => PContent::Error(v.clone()),
            "str" => PContent::Str {
                text: v.clone(),
                runs: None,
            },
            _ => PContent::Raw(t.clone(), v.clone()),
        },
        Content::Str { text, string, .. } => PContent::Str {
            text: text.clone(),
            runs: string.runs.clone(),
        },
        Content::Formula { f, cm } => {
            let mut text = f.text.clone();
            if f.t == "shared"
                && text.is_empty()
                && let Some(si) = f.si.as_deref().and_then(|s| s.trim().parse::<u32>().ok())
                && let Some(m) = wb
                    .census
                    .master_of(sheet, si)
                    .and_then(|fid| wb.census.get(fid))
            {
                let env = &wb.env;
                text = translate(
                    &m.text,
                    i64::from(at.row) - i64::from(m.at.row),
                    i64::from(at.col) - i64::from(m.at.col),
                    &|t: &str| env.is_name(t),
                )
                .unwrap_or_else(|e| format!("<untranslatable: {e}>"));
            }
            let kind = match f.t.as_str() {
                "normal" | "shared" => PKind::Plain,
                "array" => PKind::Array(f.reference.clone().unwrap_or_default()),
                "dataTable" => PKind::DataTable {
                    reference: f.reference.clone().unwrap_or_default(),
                    dt2d: f.dt2d,
                    dtr: f.dtr,
                    del1: f.del1,
                    del2: f.del2,
                    r1: f.r1.clone(),
                    r2: f.r2.clone(),
                },
                other => PKind::Other(other.to_owned()),
            };
            PContent::Formula {
                text,
                kind,
                ca: f.ca,
                aca: f.aca,
                bx: f.bx,
                other: f.other.clone(),
                cm: cm.clone(),
            }
        }
    }
}

/// The text of the `i`th `si` of the shared-string table, as it is now.
fn shared_text(wb: &mut Workbook, i: usize) -> Result<Option<String>> {
    let rels = wb.pkg.relationships(&wb.workbook_part)?;
    let Some(part) = rels
        .by_type(REL_SHARED_STRINGS)
        .next()
        .and_then(|r| rels.resolve(r))
        .filter(|p| wb.pkg.contains(p))
    else {
        return Ok(None);
    };
    let doc = wb.pkg.xml_part(&part)?;
    Ok(doc
        .root()
        .elements()
        .filter(|e| e.name().local() == "si")
        .nth(i)
        .map(item_text))
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CellState {
    #[doc(hidden)]
    pub fn ts_content(&self) -> &Content {
        &self.content
    }
    #[doc(hidden)]
    pub fn ts_content_mut(&mut self) -> &mut Content {
        &mut self.content
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl StyleComparison {
    #[doc(hidden)]
    pub fn ts_by_index(&self) -> &HashMap<u32, Option<usize>> {
        &self.by_index
    }
    #[doc(hidden)]
    pub fn ts_by_index_mut(&mut self) -> &mut HashMap<u32, Option<usize>> {
        &mut self.by_index
    }

    #[doc(hidden)]
    pub fn ts_different_pairs(&self) -> &HashSet<(u32, u32)> {
        &self.different_pairs
    }
    #[doc(hidden)]
    pub fn ts_different_pairs_mut(&mut self) -> &mut HashSet<(u32, u32)> {
        &mut self.different_pairs
    }

    #[doc(hidden)]
    pub fn ts_resolutions(&self) -> usize {
        self.resolutions
    }
    #[doc(hidden)]
    pub fn ts_resolutions_mut(&mut self) -> &mut usize {
        &mut self.resolutions
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl StyleComparison {
    #[doc(hidden)]
    pub fn ts_classes(&self) -> &HashMap<CalcCellXf, usize> {
        &self.classes
    }
    #[doc(hidden)]
    pub fn ts_classes_mut(&mut self) -> &mut HashMap<CalcCellXf, usize> {
        &mut self.classes
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CalcCellXf {
    #[doc(hidden)]
    pub fn ts_cell(&self) -> &CalcXf {
        &self.cell
    }
    #[doc(hidden)]
    pub fn ts_cell_mut(&mut self) -> &mut CalcXf {
        &mut self.cell
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl CalcXf {
    #[doc(hidden)]
    pub fn ts_components(&self) -> &[Option<usize>; 3] {
        &self.components
    }
    #[doc(hidden)]
    pub fn ts_components_mut(&mut self) -> &mut [Option<usize>; 3] {
        &mut self.components
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl StyleSeedCandidate {
    #[doc(hidden)]
    pub fn ts_new(seed: StyleSeed, base: Option<u32>, current: Option<u32>) -> Self {
        Self { seed, base, current }
    }
}
