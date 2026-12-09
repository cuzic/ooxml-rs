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
pub(crate) enum Tree {
    El {
        name: String,
        attrs: BTreeMap<String, String>,
        children: Vec<Tree>,
    },
    Text(String),
}

pub(crate) fn tree(node: &RawNode) -> Tree {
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

pub(super) struct StyleSeedCandidate {
    pub(super) seed: StyleSeed,
    pub(super) base: Option<u32>,
    pub(super) current: Option<u32>,
}

/// Index classes belong to one styles document. Growth invalidates all
/// classes: a previously omitted section can be materialized, changing an
/// old index's resolved meaning. The Journal resets this cache when it
/// replaces the shadow or exits a save that may have compacted its styles.
#[derive(Default)]
pub(super) struct StyleComparison {
    growth: Option<[u32; 7]>,
    registry_revision: u64,
    by_index: HashMap<u32, Option<usize>>,
    classes: HashMap<CalcCellXf, usize>,
    different_pairs: HashSet<(u32, u32)>,
    components: [StyleClasses<Tree>; 3],
    parents: StyleClasses<CalcXf>,
    #[cfg(test)]
    resolutions: usize,
}

impl StyleComparison {
    pub(super) fn reset(&mut self) {
        #[cfg(test)]
        let resolutions = self.resolutions;
        *self = Self::default();
        #[cfg(test)]
        {
            self.resolutions = resolutions;
        }
    }

    pub(super) fn append_changed_seeds(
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

    fn class(&mut self, lookup: Option<&StyleLookup<'_>>, index: u32) -> Option<usize> {
        *self.by_index.entry(index).or_insert_with(|| {
            #[cfg(test)]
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
struct CalcXf {
    value: Tree,
    number_format: CalcNumberFormat,
    components: [Option<usize>; 3],
}

#[derive(PartialEq, Eq, Hash)]
struct CalcCellXf {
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

struct StyleLookup<'a> {
    cells: Option<Vec<&'a RawNode>>,
    parents: Option<Vec<&'a RawNode>>,
    components: [Option<Vec<&'a RawNode>>; 3],
    custom_formats: HashMap<u32, Option<&'a str>>,
    names: HashMap<u32, Option<&'a str>>,
}

impl<'a> StyleLookup<'a> {
    fn new(root: &'a RawNode) -> Option<Self> {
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
fn component_elements_differ(a: &RawNode, b: &RawNode) -> bool {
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
pub(crate) struct CellState {
    pub(crate) present: bool,
    /// Missing `s` = 0.
    pub(crate) s: u32,
    pub(crate) content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Content {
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
pub(crate) fn state_of(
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
pub(crate) enum PContent {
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
    pub(crate) fn is_formula(&self) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn node(xml: &str) -> RawNode {
        ooxml_core::XmlDocument::parse(xml.as_bytes())
            .unwrap()
            .root()
            .clone()
    }

    #[test]
    fn tree_ignores_attribute_order_and_inter_element_whitespace() {
        let a = tree(&node(r#"<si a="1" b="2"> <r><t>x</t></r> </si>"#));
        let b = tree(&node(r#"<si b="2" a="1"><r><t>x</t></r></si>"#));
        assert_eq!(a, b);
        assert_ne!(a, tree(&node(r#"<si b="2" a="1"><r><t>y</t></r></si>"#)));
        // whitespace-only text is data when it is the content
        assert_ne!(tree(&node("<t> </t>")), tree(&node("<t></t>")));
    }

    fn state(c: &str) -> CellState {
        let mut wb = crate::workbook::Workbook::new().unwrap();
        let node = node(c);
        state_of(&mut wb, 0, CellIndex { row: 0, col: 0 }, Some(&node)).unwrap()
    }

    #[test]
    fn cm_is_part_of_a_formula_state() {
        let a = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" cm="1"><f t="array" ref="A1">1+1</f><v>2</v></c>"#);
        let b = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f t="array" ref="A1">1+1</f><v>2</v></c>"#);
        assert_ne!(a, b);
        // value equality of booleans, the cache is not compared
        let c = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f ca="true">1+1</f><v>2</v></c>"#);
        let d = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f ca="1">1+1</f><v>3</v></c>"#);
        assert_eq!(c, d);
        assert_ne!(c, state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f>1+1</f></c>"#));
    }

    #[test]
    fn a_string_state_is_its_text_runs_and_kind() {
        let plain = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" t="inlineStr"><is><t>ab</t></is></c>"#);
        let rich = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" t="inlineStr"><is><r><t>a</t></r><r><t>b</t></r></is></c>"#);
        assert_ne!(plain, rich, "runs");
        let Content::Str { text, .. } = &rich.content else {
            panic!("{rich:?}")
        };
        assert_eq!(text, "ab");
    }

    #[test]
    fn calc_xfs_resolve_equivalent_styles_with_different_component_indices() {
        let doc = style_document(r#"<fonts><font><b/></font><font><b/></font><font><i/></font></fonts><cellXfs><xf fontId="0"/><xf fontId="1"/><xf fontId="2"/></cellXfs>"#);
        let [a, b, c, missing] = classify(doc.root(), [0, 1, 2, 3]);
        assert!(a.is_some());
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(missing.is_none());
    }

    #[test]
    fn calc_xfs_resolve_number_format_codes_and_named_styles() {
        let doc = style_document(r#"<numFmts><numFmt numFmtId="164" formatCode="0.0"/><numFmt numFmtId="165" formatCode="0.0"/></numFmts><cellStyleXfs><xf/><xf/></cellStyleXfs><cellXfs><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="165" xfId="1"/></cellXfs><cellStyles><cellStyle xfId="0" name="One"/><cellStyle xfId="1" name="Two"/></cellStyles>"#);
        let [a, b, c] = classify(doc.root(), [0, 1, 2]);
        assert!(a.is_some());
        assert_eq!(a, b);
        assert_ne!(b, c);
    }

    #[test]
    fn calc_xfs_do_not_equate_unresolved_references() {
        for xml in [
            "",
            r#"<cellXfs><xf fontId="1"/></cellXfs>"#,
            r#"<cellXfs><xf xfId="1"/></cellXfs>"#,
            r#"<cellXfs><xf fontId="bad"/></cellXfs>"#,
            r#"<cellXfs><xf numFmtId="164"/></cellXfs>"#,
            r#"<cellXfs><xf/><mc:AlternateContent/></cellXfs>"#,
        ] {
            let doc = style_document(xml);
            assert_eq!(classify(doc.root(), [0]), [None], "{xml}");
        }
    }

    fn classify<const N: usize>(root: &RawNode, indices: [u32; N]) -> [Option<usize>; N] {
        let lookup = StyleLookup::new(root);
        let mut cache = StyleComparison::default();
        indices.map(|index| cache.class(lookup.as_ref(), index))
    }

    #[test]
    fn style_comparison_drops_old_resolutions_when_fonts_appear() {
        use crate::journal::tests::fixtures::{custom_styles, package};

        let mut styles = custom_styles(false).replace("fontId=\"1\"", "fontId=\"0\"");
        let font_start = styles.find("<fonts").unwrap();
        let font_end = styles.find("</fonts>").unwrap() + "</fonts>".len();
        styles.replace_range(font_start..font_end, "");
        let mut workbook = Workbook::from_bytes(package(
            &[("Sheet1", r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#.into())],
            &[],
            None,
            &styles,
        )).unwrap();
        let compare = |cache: &mut StyleComparison, workbook: &Workbook| {
            let mut seeds = Vec::new();
            cache.append_changed_seeds(
                workbook,
                vec![StyleSeedCandidate {
                    seed: (0, CellIndex { row: 0, col: 0 }, 1),
                    base: Some(0),
                    current: Some(1),
                }],
                &mut seeds,
            );
            seeds
        };

        let mut cache = StyleComparison::default();
        assert_eq!(compare(&mut cache, &workbook).len(), 1);
        assert_eq!(cache.classes.len(), 2);
        assert!(cache.classes.keys().all(|xf| xf.cell.components[0].is_none()));
        let font = crate::Font { name: "New benchmark font".into(), ..crate::Font::default() };
        workbook.worksheet().unwrap().cell_mut(0, 0).unwrap().set_font(&font).unwrap();
        let mut uncached = StyleComparison::default();
        assert_eq!(compare(&mut cache, &workbook), compare(&mut uncached, &workbook));
        assert!(cache.classes.keys().all(|xf| xf.cell.components[0].is_some()));
        assert!(cache.classes == uncached.classes);
    }

    fn style_journal_fixture() -> Vec<u8> {
        use crate::journal::tests::fixtures::{custom_styles, package};
        let sheet = r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("color",A1)</f><v>0</v></c><c r="C1"><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#;
        package(
            &[("Sheet1", sheet.into()), ("Other", "<sheetData/>".into())],
            &[],
            None,
            &custom_styles(true),
        )
    }

    #[test]
    fn style_comparison_refreshes_after_registry_growth_and_sheet_rebuild() {
        use crate::journal::Journal;
        use crate::journal::op::{Api, BarrierCall, CellCall, OpInput, OpKind, SheetCall};
        use crate::journal::tests::fixtures::{custom_styles, package};
        use crate::journal::tests::{at, c1, red};

        let ren = |name: &str, new_name: &str| OpInput {
            sheet: 0,
            kind: OpKind::Sheet(SheetCall::Rename { name: name.into(), new_name: new_name.into() }),
        };

        let mut styles = custom_styles(true).replace(
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
            r#"<xf numFmtId="0" fontId="1" fillId="1" borderId="0" xfId="0" applyFont="1"/>"#,
        );
        let fills_start = styles.find("<fills").unwrap();
        let fills_end = styles.find("</fills>").unwrap() + "</fills>".len();
        styles.replace_range(fills_start..fills_end, "");
        let fixture = package(
            &[
                ("Sheet1", r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("format",A1)</f><v>0</v></c><c r="C1"><v>3</v></c></row></sheetData>"#.into()),
                ("Other", "<sheetData/>".into()),
            ],
            &[],
            None,
            &styles,
        );

        let boundaries = [
            ren("First", "Second"),
            OpInput { sheet: 1, kind: OpKind::Barrier {
                range: None, call: BarrierCall::SetSheetState(crate::SheetState::Hidden),
            } },
        ];
        // A structural op either deactivates the styles registry (the hook) or
        // keeps it across the rebuild (ADR-0024, PR #554); the cache must
        // refresh either way.
        for drops in [true, false] {
            crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(drops));
            for boundary in boundaries.clone() {
                let mut journal = Journal::open(fixture.clone()).unwrap();
                journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
                journal.append(Api::Native, ren("Other", "First")).unwrap();
                assert_eq!(journal.shadow().cached_style_growth_mark().is_none(), drops);
                let touches_a1 = |j: &mut Journal| j.calc_inputs().unwrap().style_seeds.iter()
                    .any(|&(sheet, cell, _)| sheet == 0 && cell == at("A1"));
                assert!(touches_a1(&mut journal));
                journal.append(Api::Native, c1("C1", CellCall::Fill(red()))).unwrap();
                assert!(journal.shadow().cached_style_growth_mark().is_some());
                journal.append(Api::Native, boundary).unwrap();
                assert_eq!(journal.shadow().cached_style_growth_mark().is_none(), drops);

                let cached = touches_a1(&mut journal);
                journal.style_comparison.reset();
                let uncached = touches_a1(&mut journal);
                assert!(!uncached, "style registry filled the formerly absent reserved fill (drops {drops})");
                assert!(!cached, "the carried style change no longer needs to seed A1 (drops {drops})");
            }
        }
        crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
    }

    #[test]
    fn style_comparison_reports_earlier_lookup_error_before_content_error() {
        use crate::journal::Journal;
        use crate::journal::op::{Api, CellCall};
        use crate::journal::tests::{c1, num};

        let mut journal = Journal::open(style_journal_fixture()).unwrap();
        journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
        journal.append(Api::Native, num("A2", 5.0)).unwrap();

        // Inject distinct failures after the successful writes, which
        // normally preflight every cell they would make a seed.
        let shadow = journal.shadow_mut();
        let part = shadow.sheets[0].part.clone().unwrap();
        let xml = concat!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" "#,
            r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
            r#"<sheetData><row r="1"><c r="A1"><mc:AlternateContent><mc:Fallback/></mc:AlternateContent></c></row>"#,
            r#"<row r="2"><mc:AlternateContent><mc:Fallback/></mc:AlternateContent><c r="A2"/></row></sheetData>"#,
            r#"</worksheet>"#,
        );
        *shadow.pkg.xml_part_mut(&part).unwrap() = ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap();
        shadow.indexes.clear();
        std::assert_matches!(
            journal.calc_inputs(),
            Err(crate::Error::Core(ooxml_core::Error::UnresolvedSibling(name)))
                if name == QName::new("http://schemas.openxmlformats.org/spreadsheetml/2006/main", "c")
        );
    }

    #[test]
    fn style_comparison_reuses_equivalence_and_rebuilds_with_the_shadow() {
        use crate::journal::Journal;
        use crate::journal::op::{Api, CellCall};
        use crate::journal::tests::{c1, num};

        let fixture = style_journal_fixture();
        let mut journal = Journal::open(fixture.clone()).unwrap();
        journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
        assert!(journal.calc_inputs().unwrap().style_seeds.is_empty());
        assert_eq!(journal.style_comparison.by_index.len(), 2);
        let cached = journal.style_comparison.by_index.clone();
        let resolutions = journal.style_comparison.resolutions;
        journal.append(Api::Native, num("C1", 5.0)).unwrap();
        assert!(journal.calc_inputs().unwrap().style_seeds.is_empty());
        assert_eq!(journal.style_comparison.by_index, cached);
        assert_eq!(journal.style_comparison.resolutions, resolutions);
        journal.rebuild().unwrap();
        assert!(journal.style_comparison.by_index.is_empty());
        assert!(journal.calc_inputs().unwrap().style_seeds.is_empty());
    }

    #[test]
    fn style_comparison_retains_chart_prefixes_and_resets_after_r4() {
        use crate::journal::Journal;
        use crate::journal::op::{Api, CellCall, OpInput, OpKind, SheetCall};
        use crate::journal::tests::c1;

        let font = crate::Font { name: "Following font".into(), ..crate::Font::default() };
        let chart = crate::Chart::new(crate::ChartType::Column)
            .series(crate::Series::values("Sheet1!$B$1:$B$1"));
        let operations = [
            c1("A1", CellCall::StyleIndex(4)),
            OpInput { sheet: 0, kind: OpKind::Sheet(SheetCall::AddChart {
                name: "Plot".into(), chart: Box::new(chart), position: 2,
            }) },
            c1("A2", CellCall::Font(font)),
        ];
        let fixture = style_journal_fixture();
        let mut journal = Journal::open(fixture.clone()).unwrap();
        let mut reference = Journal::open(fixture).unwrap();
        for input in operations {
            reference.style_comparison.reset();
            reference.append(Api::Native, input.clone()).unwrap();
            journal.append(Api::Native, input).unwrap();
        }
        assert_eq!(
            journal.calc_inputs().unwrap().style_seeds,
            reference.calc_inputs().unwrap().style_seeds,
        );
        journal.rebuild().unwrap();
        assert_eq!(journal.shadow().to_bytes().unwrap(), reference.shadow().to_bytes().unwrap());

        // A failed save rebuilds the accepted prefix (including AddChart)
        // and must clear even the cache filled during that recovery.
        #[cfg(feature = "fault-injection")]
        {
            use crate::journal::JournalError;
            use crate::journal::commit::SaveStep;

            journal.save_fault = Some((SaveStep::Compact, false));
            std::assert_matches!(journal.save(), Err(JournalError::Internal { .. }));
            assert_eq!(journal.shadow().to_bytes().unwrap(), reference.shadow().to_bytes().unwrap());
            assert!(journal.style_comparison.by_index.is_empty());
        }

        reference.style_comparison.reset();
        assert_eq!(journal.save().unwrap(), reference.save().unwrap());
        assert!(journal.style_comparison.by_index.is_empty());
    }

    /// With the registries kept across a structural rebuild (PR #554) and across
    /// a Rebase save (C6), R3's cached comparison must answer as a cold one
    /// does. The reference resets the cache before every read.
    #[test]
    fn style_comparison_matches_cold_answers_across_kept_registries_and_rebase_save() {
        use crate::journal::ids::{Axis, StepKind};
        use crate::journal::op::{Api, CellCall, OpInput, OpKind, SheetCall};
        use crate::journal::tests::c1;
        use crate::journal::{Journal, SavePolicy};

        let font = |name: &str| crate::Font { name: name.into(), ..crate::Font::default() };
        let rows = OpInput { sheet: 0, kind: OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at: 5, count: 1 } };
        let fixture = style_journal_fixture();
        let mut journal = Journal::open(fixture.clone()).unwrap();
        let mut reference = Journal::open(fixture).unwrap();
        for j in [&mut journal, &mut reference] {
            j.set_save_policy(SavePolicy::Rebase);
        }
        let seeds = |j: &mut Journal, cold: bool| {
            if cold {
                j.style_comparison.reset();
            }
            j.calc_inputs().unwrap().style_seeds
        };
        let both = |journal: &mut Journal, reference: &mut Journal, input: OpInput| {
            journal.append(Api::Native, input.clone()).unwrap();
            reference.append(Api::Native, input).unwrap();
            assert_eq!(seeds(journal, false), seeds(reference, true));
        };

        both(&mut journal, &mut reference, c1("A1", CellCall::StyleIndex(4)));
        assert!(!journal.style_comparison.by_index.is_empty(), "the cache is filled");
        let revision = journal.shadow().style_registry_revision;
        let add = OpInput { sheet: 0, kind: OpKind::Sheet(SheetCall::Add { name: "Sx".into(), position: 2, id: None }) };
        for structural in [add, rows] {
            both(&mut journal, &mut reference, structural);
            assert!(journal.shadow().cached_style_growth_mark().is_some(), "the structural op kept the registry");
            both(&mut journal, &mut reference, c1("A2", CellCall::Font(font("Grown"))));
        }
        assert!(journal.shadow().style_registry_revision != revision);

        // a save that renumbers fonts (same counts), then more style writes:
        // every pair of target indices, so a comparison cached from the old
        // numbering cannot match the cold answer by luck
        let mut differing = 0;
        for first in 0..7 {
            for second in 0..7 {
                let fixture = style_journal_fixture();
                let mut journal = Journal::open(fixture.clone()).unwrap();
                let mut reference = Journal::open(fixture).unwrap();
                for j in [&mut journal, &mut reference] {
                    j.set_save_policy(SavePolicy::Rebase);
                }
                both(&mut journal, &mut reference, c1("A2", CellCall::Font(font("Earlier"))));
                both(&mut journal, &mut reference, c1("A1", CellCall::Font(font("Later"))));
                both(&mut journal, &mut reference, c1("C1", CellCall::StyleIndex(4)));
                assert_eq!(journal.save().unwrap(), reference.save().unwrap());
                both(&mut journal, &mut reference, c1("A1", CellCall::StyleIndex(first)));
                both(&mut journal, &mut reference, c1("A2", CellCall::StyleIndex(second)));
                differing += usize::from(!seeds(&mut journal, false).is_empty());
                assert_eq!(journal.save().unwrap(), reference.save().unwrap());
            }
        }
        assert!(differing > 0);
    }

    /// Review round 8 (m1): a Rebase save that renumbers styles at equal counts
    /// changes neither the registry revision nor the growth mark, so only the
    /// reset at the end of `save()` keeps R3's cached comparison from going
    /// stale. The output of the second session must equal a reopened Journal's.
    #[test]
    fn save_exit_reset_keeps_r3_style_comparison_fresh_after_same_count_renumbering() {
        use crate::journal::op::{Api, CellCall};
        use crate::journal::tests::c1;
        use std::io::Read;
        use crate::journal::tests::fixtures::package;
        use crate::journal::{Journal, SavePolicy};

        // Two fonts that equal the canonical form of `Font { name, .. }` as
        // trees but differ from it as bytes (the whitespace), so the registry
        // appends fresh fonts for the writes below and R4 renumbers them.
        let spaced = |name: &str| format!(
            r#"<font> <sz val="11"/><color theme="1"/><name val="{name}"/><family val="2"/><scheme val="minor"/> </font>"#
        );
        let calibri = r#"<font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
        let styles = format!(
            r#"<fonts count="3">{calibri}{}{}</fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/>"#,
            spaced("Probe"), spaced("Other"),
        );
        let sheet = r#"<sheetData><row r="1"><c r="A1" s="2"><v>1</v></c><c r="B1"><f>CELL("color",E1)</f><v>0</v></c><c r="D1" s="1"><v>4</v></c><c r="E1" s="1"><v>5</v></c></row></sheetData>"#;
        let fixture = package(&[("Sheet1", sheet.into())], &[], None, &styles);
        let font = |name: &str| crate::Font { name: name.into(), ..crate::Font::default() };

        let mut warm = Journal::open(fixture).unwrap();
        warm.set_save_policy(SavePolicy::Rebase);
        warm.append(Api::Native, c1("D1", CellCall::Font(font("Probe")))).unwrap();
        warm.append(Api::Native, c1("A1", CellCall::Font(font("Other")))).unwrap();
        let first = warm.save().unwrap();
        let revision = warm.shadow().style_registry_revision;

        // Reopening the first output gives the cold answer for the same edit.
        let mut cold = Journal::open(first).unwrap();
        cold.set_save_policy(SavePolicy::Rebase);
        let edit = c1("E1", CellCall::StyleIndex(3));
        warm.append(Api::Native, edit.clone()).unwrap();
        cold.append(Api::Native, edit).unwrap();
        assert_eq!(warm.shadow().style_registry_revision, revision, "no rebuild between the sessions");
        let warm_out = warm.save().unwrap();
        let cold_out = cold.save().unwrap();

        let text = |name: &str| {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(&warm_out)).unwrap();
            let mut body = String::new();
            z.by_name(name).unwrap().read_to_string(&mut body).unwrap();
            body
        };
        let sheet = text("xl/worksheets/sheet1.xml");
        assert!(!sheet.contains(r#"<c r="B1"><f>CELL("color",E1)</f><v>"#), "B1 cache dropped: {sheet}");
        assert!(text("xl/workbook.xml").contains("fullCalcOnLoad"), "the flag");
        assert_eq!(warm_out, cold_out);
    }

    #[test]
    fn style_comparison_reset_covers_same_count_r4_remap() {
        use crate::journal::Journal;
        use crate::journal::commit::SaveMutant;
        use crate::journal::op::{Api, CellCall};
        use crate::journal::tests::c1;

        let mut journal = Journal::open(style_journal_fixture()).unwrap();
        for (address, name) in [("A2", "Earlier font"), ("A1", "Later font")] {
            let font = crate::Font { name: name.into(), ..crate::Font::default() };
            journal.append(Api::Native, c1(address, CellCall::Font(font))).unwrap();
        }
        assert_eq!(journal.calc_inputs().unwrap().style_seeds.len(), 2);
        assert!(!journal.style_comparison.different_pairs.is_empty());
        let prior_growth = journal.shadow().cached_style_growth_mark().unwrap();
        let a1_before = journal.shadow_mut().worksheet().unwrap().effective_cell_style_index(0, 0).unwrap();
        // Keep the compacted document to prove that reopening alone is not
        // what invalidates comparisons when R4 reuses the existing counts.
        journal.mutant = Some(SaveMutant::NoReopen);
        journal.save().unwrap();
        let a1_after = journal.shadow_mut().worksheet().unwrap().effective_cell_style_index(0, 0).unwrap();
        assert_ne!(a1_before, a1_after);
        assert_eq!(journal.shadow().cached_style_growth_mark(), Some(prior_growth));
        assert!(journal.style_comparison.by_index.is_empty());
        assert!(journal.style_comparison.different_pairs.is_empty());
    }

    #[test]
    fn component_prefilter_leaves_attribute_order_and_text_to_resolved_equality() {
        let first = node(r#"<font a="1" b="2"><name val="A"/>x</font>"#);
        let reordered = node(r#"<font b="2" a="1"><name val="A"/>x</font>"#);
        let different_text = node(r#"<font a="1" b="2"><name val="A"/>y</font>"#);
        let different_element = node(r#"<font a="1" b="2"><name val="B"/>x</font>"#);
        assert!(!component_elements_differ(&first, &reordered));
        assert!(!component_elements_differ(&first, &different_text));
        assert_eq!(tree(&first), tree(&reordered));
        assert_ne!(tree(&first), tree(&different_text));
        assert!(component_elements_differ(&first, &different_element));
    }

    #[test]
    fn style_comparison_fast_path_preserves_equal_duplicate_components() {
        use crate::journal::tests::fixtures::package;

        let styles = concat!(
            r#"<fonts count="3"><font><name val="A"/></font><font><name val="A"/></font><font><name val="B"/></font></fonts>"#,
            r#"<cellXfs count="3"><xf fontId="0"/><xf fontId="1"/><xf fontId="2"/></cellXfs>"#,
        );
        let workbook = Workbook::from_bytes(package(
            &[("Sheet1", "<sheetData/>".into())],
            &[],
            None,
            styles,
        )).unwrap();
        let a = CellIndex { row: 0, col: 0 };
        let b = CellIndex { row: 1, col: 0 };
        let candidates = vec![
            StyleSeedCandidate { seed: (0, a, 1), base: Some(0), current: Some(1) },
            StyleSeedCandidate { seed: (0, b, 2), base: Some(0), current: Some(2) },
        ];
        let mut cache = StyleComparison::default();
        let mut seeds = Vec::new();
        cache.append_changed_seeds(&workbook, candidates, &mut seeds);
        assert_eq!(seeds, [(0, b, 2)]);
        assert_eq!(cache.different_pairs, [(0, 2)].into());
    }

    fn style_document(content: &str) -> ooxml_core::XmlDocument {
        let xml = format!(
            r#"<styleSheet xmlns="{}" xmlns:mc="{}">{content}</styleSheet>"#,
            crate::SML_NS, ooxml_core::name::MC_NS,
        );
        ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap()
    }
}
