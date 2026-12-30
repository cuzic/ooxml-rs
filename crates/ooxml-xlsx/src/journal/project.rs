//! The projection P of oracle 1 (ADR-0024 "Test oracles" 1), over serialized
//! bytes, with its exclusions only. The predicates that justify them are J1's.
//!
//! P is a map from a path to the debug form of the typed model of that item
//! (cells, rows, parts), so two models are equal when every item is, and
//! [`first_diff`] names the first item that is not.

use std::collections::{BTreeMap, HashMap};

use ooxml_core::opc::Relationships;
use ooxml_core::{Package, QName, RawNode};

use super::state::{Tree, tree};
use crate::cell_state::FormulaState;
use crate::census::SheetKind;
use crate::formula::translate::translate;
use crate::reference::{CellIndex, MAX_COLS};
use crate::workbook::{REL_CALC_CHAIN, REL_METADATA, REL_SHARED_STRINGS, Workbook};

#[derive(Debug, PartialEq, Eq)]
pub struct Model(BTreeMap<String, String>);

#[cfg(feature = "test-support")]
impl Model {
    #[doc(hidden)]
    pub fn ts_0(&self) -> &BTreeMap<String, String> {
        &self.0
    }
}

/// The path of the first item that differs (an item present on one side only counts).
pub fn first_diff(a: &Model, b: &Model) -> Option<String> {
    let mut keys: Vec<&String> = a.0.keys().chain(b.0.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .find(|k| a.0.get(*k) != b.0.get(*k))
        .map(|k| format!("{k}: {:?} vs {:?}", a.0.get(k), b.0.get(k)))
}

/// The paths of every item that differs.
pub fn diff_keys(a: &Model, b: &Model) -> Vec<String> {
    let mut keys: Vec<&String> = a.0.keys().chain(b.0.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter().filter(|k| a.0.get(*k) != b.0.get(*k)).cloned().collect()
}

/// A cell value as P sees it: storage is not a type (decision A4).
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    /// The bits of the parsed `v` text.
    Number(u64),
    Str {
        text: String,
        runs: Option<Runs>,
    },
    Bool(bool),
    Error(String),
    Empty,
    /// A formula cell or an array/data-table result cell: the cache is excluded.
    Cache,
}

/// The shape of an `f` element. Normal and shared formulas are both `Plain`:
/// the group is storage (decision A4).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FormulaKind {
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
    /// A `t` the schema does not list.
    Other(String),
}

/// The attributes of an `f` element that are neither the group's shape nor
/// the data table's (PR 159 review, round 1 m3).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FormulaAttrs {
    ca: bool,
    aca: bool,
    bx: bool,
    other: Vec<(String, String, String)>,
}

/// A cell of the Base as an op that would write it back (the generator's "revert").
#[derive(Clone, Debug)]
pub struct BaseCell {
    pub(crate) sheet: usize,
    pub(crate) at: CellIndex,
    pub(crate) value: Val,
    pub(crate) formula: Option<String>,
    /// A shared-group member or an array/data-table cell.
    pub(crate) group: bool,
    /// The text is stored inline (`t="inlineStr"`), so a revert writes it inline.
    pub(crate) inline: bool,
    /// The resolved style (by content, not index), debug form.
    pub(crate) style: String,
    /// The formula's kind and attributes (`ca`, array range, data table), debug form.
    pub(crate) formula_shape: String,
    /// A storage type P does not model (`t="d"`, an unknown `t`) or an
    /// unparsable number: the raw `t` and `v`, which P compares (`value` is
    /// `Empty` then). Content as P compares it includes this (ADR-0024 §4.4, R3).
    pub(crate) raw: Option<(Option<String>, String)>,
}

pub fn project(bytes: &[u8]) -> Model {
    read(bytes).0
}

pub fn base_cells(bytes: &[u8]) -> Vec<BaseCell> {
    read(bytes).1
}

fn local<'a>(n: &'a RawNode, name: &str) -> Option<&'a RawNode> {
    n.elements().find(|e| e.name().local() == name)
}

fn attr<'a>(n: &'a RawNode, name: &'static str) -> Option<&'a str> {
    n.attr(QName::new("", name))
}

fn el_name(t: &Tree) -> Option<&str> {
    match t {
        Tree::El { name, .. } => Some(name),
        Tree::Text(_) => None,
    }
}

/// Removes the children named `names` of the top element.
fn drop_children(t: &mut Tree, names: &[&str]) {
    if let Tree::El { children, .. } = t {
        children.retain(|c| {
            el_name(c).is_none_or(|n| !names.contains(&n.rsplit('}').next().unwrap_or(n)))
        });
    }
}

/// An attribute's key: the local name, `{ns}local` when it has a namespace.
fn akey(n: &ooxml_core::XName) -> String {
    if n.ns().is_empty() {
        n.local().to_owned()
    } else {
        format!("{{{}}}{}", n.ns(), n.local())
    }
}

fn child_named<'a>(t: &'a Tree, name: &str) -> Option<&'a Tree> {
    match t {
        Tree::El { children, .. } => children
            .iter()
            .find(|c| el_name(c).is_some_and(|n| n.rsplit('}').next() == Some(name))),
        Tree::Text(_) => None,
    }
}

fn list_of(t: &Tree, name: &str) -> Vec<Tree> {
    match child_named(t, name) {
        Some(Tree::El { children, .. }) => children.clone(),
        _ => Vec::new(),
    }
}

/// `styles.xml`'s tables, for resolving an `s` to its content.
struct Styles {
    numfmts: HashMap<u32, String>,
    fonts: Vec<Tree>,
    fills: Vec<Tree>,
    borders: Vec<Tree>,
    style_xfs: Vec<Tree>,
    xfs: Vec<Tree>,
    /// `(xfId, name)` of each `cellStyle`.
    names: Vec<(u32, String)>,
}

fn attr_of<'a>(t: &'a Tree, a: &str) -> Option<&'a str> {
    match t {
        Tree::El { attrs, .. } => attrs.get(a).map(String::as_str),
        Tree::Text(_) => None,
    }
}

impl Styles {
    fn read(root: &RawNode) -> Styles {
        let t = tree(root);
        let numfmts = list_of(&t, "numFmts")
            .iter()
            .filter_map(|n| {
                Some((
                    attr_of(n, "numFmtId")?.parse().ok()?,
                    attr_of(n, "formatCode")?.to_owned(),
                ))
            })
            .collect();
        let names = list_of(&t, "cellStyles")
            .iter()
            .filter_map(|n| {
                Some((
                    attr_of(n, "xfId")?.parse().ok()?,
                    attr_of(n, "name")?.to_owned(),
                ))
            })
            .collect();
        Styles {
            numfmts,
            fonts: list_of(&t, "fonts"),
            fills: list_of(&t, "fills"),
            borders: list_of(&t, "borders"),
            style_xfs: list_of(&t, "cellStyleXfs"),
            xfs: list_of(&t, "cellXfs"),
            names,
        }
    }

    /// An `xf` with its table references replaced by the entries they name.
    fn resolve_xf(&self, xf: &Tree, with_style: bool) -> Tree {
        let Tree::El {
            name,
            mut attrs,
            mut children,
        } = xf.clone()
        else {
            panic!("an xf is an element")
        };
        // an index that does not parse stays on the xf as the raw attribute
        // (it is a difference, not a 0)
        let id = |attrs: &mut BTreeMap<String, String>, a: &str| match attrs
            .get(a)
            .map(|v| v.trim().parse::<usize>())
        {
            Some(Ok(i)) => {
                attrs.remove(a);
                i
            }
            _ => 0,
        };
        let num = id(&mut attrs, "numFmtId") as u32;
        attrs.insert(
            "numFmt".into(),
            self.numfmts
                .get(&num)
                .cloned()
                .unwrap_or_else(|| format!("builtin:{num}")),
        );
        for (a, list, n) in [
            ("fontId", &self.fonts, "font"),
            ("fillId", &self.fills, "fill"),
            ("borderId", &self.borders, "border"),
        ] {
            let i = id(&mut attrs, a);
            children.push(Tree::El {
                name: format!("resolved-{n}"),
                attrs: BTreeMap::new(),
                children: list.get(i).cloned().into_iter().collect(),
            });
        }
        if with_style {
            let i = id(&mut attrs, "xfId");
            let mut link = vec![];
            if let Some(sx) = self.style_xfs.get(i) {
                link.push(self.resolve_xf(sx, false));
            }
            if let Some((_, n)) = self.names.iter().find(|(x, _)| *x as usize == i) {
                link.push(Tree::Text(n.clone()));
            }
            children.push(Tree::El {
                name: "resolved-xfId".into(),
                attrs: BTreeMap::new(),
                children: link,
            });
        }
        Tree::El {
            name,
            attrs,
            children,
        }
    }

    /// The content of cell format `s`; panics when it is out of range.
    fn resolve(&self, s: u32) -> Tree {
        let xf = self.xfs.get(s as usize).unwrap_or_else(|| {
            panic!(
                "style index {s} is out of range ({} cellXfs)",
                self.xfs.len()
            )
        });
        self.resolve_xf(xf, true)
    }
}

const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

/// How P reads an `s`: through the style table, or raw when the table cannot
/// be modeled.
enum StyleTable {
    Table(Styles),
    /// The table has an `mc:AlternateContent` child: cells keep the raw `s`.
    Opaque,
    /// No styles part: only `s = 0` is valid.
    Missing,
}

impl StyleTable {
    fn read(root: Option<&RawNode>) -> StyleTable {
        let Some(root) = root else {
            return StyleTable::Missing;
        };
        if root
            .elements()
            .any(|e| e.name().local() == "AlternateContent")
        {
            return StyleTable::Opaque;
        }
        StyleTable::Table(Styles::read(root))
    }

    /// The content of the `s` attribute text `s`.
    fn resolve(&self, s: &str) -> Tree {
        match self {
            StyleTable::Table(t) => t.resolve(s.trim().parse().expect("s")),
            StyleTable::Opaque => Tree::Text(format!("raw s {}", s.trim())),
            StyleTable::Missing => {
                assert_eq!(s.trim(), "0", "style {s} but no styles part");
                Tree::Text("<no styles>".into())
            }
        }
    }
}

/// `xl/metadata.xml`'s tables, for resolving `cm` and `vm` to their content.
struct Meta {
    types: Vec<Tree>,
    future: HashMap<String, Vec<Tree>>,
    cell: Vec<Tree>,
    value: Vec<Tree>,
}

impl Meta {
    fn read(root: &RawNode) -> Meta {
        let t = tree(root);
        let mut by_name: HashMap<String, Vec<Tree>> = HashMap::new();
        if let Tree::El { children, .. } = &t {
            for c in children {
                if el_name(c).is_some_and(|n| n.rsplit('}').next() == Some("futureMetadata")) {
                    let name = attr_of(c, "name").unwrap_or_default().to_owned();
                    let bks = match c {
                        Tree::El { children, .. } => children.clone(),
                        Tree::Text(_) => Vec::new(),
                    };
                    by_name.entry(name).or_default().extend(bks);
                }
            }
        }
        Meta {
            types: list_of(&t, "metadataTypes"),
            future: by_name,
            cell: list_of(&t, "cellMetadata"),
            value: list_of(&t, "valueMetadata"),
        }
    }

    /// Block `k` (1-based) of `list` with its `rc` references replaced by what
    /// they name. Panics when a reference is out of range.
    fn block(&self, list: &[Tree], k: &str, what: &str) -> Tree {
        let i: usize = k.trim().parse().expect("a number");
        let bk = i
            .checked_sub(1)
            .and_then(|i| list.get(i))
            .unwrap_or_else(|| panic!("{what}={k} is out of range ({} blocks)", list.len()));
        let Tree::El {
            name,
            attrs,
            children,
        } = bk.clone()
        else {
            panic!("a block is an element")
        };
        let children = children
            .into_iter()
            .map(|rc| match rc {
                Tree::El {
                    name,
                    mut attrs,
                    mut children,
                } if name.rsplit('}').next() == Some("rc") => {
                    let t: usize = attrs
                        .remove("t")
                        .and_then(|t| t.parse().ok())
                        .expect("rc/@t");
                    let ty = t
                        .checked_sub(1)
                        .and_then(|t| self.types.get(t))
                        .unwrap_or_else(|| panic!("rc t={t} is out of range"));
                    children.push(Tree::El {
                        name: "resolved-type".into(),
                        attrs: BTreeMap::new(),
                        children: vec![ty.clone()],
                    });
                    if let Some(bks) = attr_of(ty, "name").and_then(|n| self.future.get(n)) {
                        let v: usize = attrs
                            .remove("v")
                            .and_then(|v| v.parse().ok())
                            .expect("rc/@v");
                        children.push(Tree::El {
                            name: "resolved-v".into(),
                            attrs: BTreeMap::new(),
                            children: vec![
                                bks.get(v)
                                    .unwrap_or_else(|| panic!("rc v={v} is out of range"))
                                    .clone(),
                            ],
                        });
                    }
                    Tree::El {
                        name,
                        attrs,
                        children,
                    }
                }
                other => other,
            })
            .collect();
        Tree::El {
            name,
            attrs,
            children,
        }
    }
}

/// The text and runs of an `si` or `is`.
type Runs = Vec<(Option<Tree>, String)>;

fn string_of(n: &RawNode) -> (String, Option<Runs>) {
    let t_of = |e: &RawNode| {
        e.elements()
            .filter(|c| c.name().local() == "t")
            .map(|c| c.text().into_owned())
            .collect::<String>()
    };
    if n.elements().any(|c| c.name().local() == "r") {
        let runs: Vec<(Option<Tree>, String)> = n
            .elements()
            .filter(|c| c.name().local() == "r")
            .map(|r| (local(r, "rPr").map(tree), t_of(r)))
            .collect();
        let text = runs.iter().map(|(_, t)| t.as_str()).collect();
        (text, Some(runs))
    } else {
        (t_of(n), None)
    }
}

fn str_val(n: &RawNode) -> Val {
    let (text, runs) = string_of(n);
    Val::Str { text, runs }
}

/// The part a workbook relationship of type `ty` names, if the package has it.
fn related(pkg: &Package, rels: &Relationships, ty: &str) -> Option<String> {
    rels.by_type(ty)
        .next()
        .and_then(|r| rels.resolve(r))
        .filter(|p| pkg.contains(p))
}

fn rels_part_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

fn read(bytes: &[u8]) -> (Model, Vec<BaseCell>) {
    let mut pkg = Package::from_bytes(bytes.to_vec()).expect("package");
    let wb = Workbook::from_bytes(bytes.to_vec()).expect("workbook");
    let is_name = |t: &str| wb.env.is_name(t);
    let sheet_parts: Vec<(usize, String)> = wb
        .sheets
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SheetKind::Worksheet)
        .filter_map(|(i, s)| s.part.clone().map(|p| (i, p)))
        .collect();
    let wb_rels = pkg
        .relationships(wb.workbook_part())
        .expect("workbook relationships");
    let styles_part = related(&pkg, &wb_rels, REL_STYLES);
    let sst_part = related(&pkg, &wb_rels, REL_SHARED_STRINGS);
    let calc_chain = related(&pkg, &wb_rels, REL_CALC_CHAIN);
    let metadata = related(&pkg, &wb_rels, REL_METADATA);
    let styles = StyleTable::read(
        styles_part
            .as_ref()
            .map(|p| pkg.xml_part(p).expect("styles").root().clone())
            .as_ref(),
    );
    let sst: Vec<RawNode> = match &sst_part {
        Some(p) => pkg
            .xml_part(p)
            .expect("sst")
            .root()
            .elements()
            .filter(|e| e.name().local() == "si")
            .cloned()
            .collect(),
        None => Vec::new(),
    };
    let meta = metadata
        .as_ref()
        .map(|p| Meta::read(pkg.xml_part(p).expect("metadata").root()));
    // the parts a Commit may add, rewrite or drop by itself (oracle 1's
    // exclusions), found by relationship and not by name
    let mut excluded: Vec<String> = Vec::new();
    for p in [&calc_chain, &metadata].into_iter().flatten() {
        excluded.push(p.clone());
        excluded.push(rels_part_of(p));
    }
    let excluded = |name: &str| excluded.iter().any(|e| e == name);
    let names: Vec<String> = pkg.part_names().map(str::to_owned).collect();
    let mut m: BTreeMap<String, String> = BTreeMap::new();
    let mut base = Vec::new();
    m.insert(
        "parts".into(),
        format!(
            "{:?}",
            names.iter().filter(|n| !excluded(n)).collect::<Vec<_>>()
        ),
    );
    for name in &names {
        if excluded(name) || Some(name) == sst_part.as_ref() {
            continue;
        }
        if let Some((sheet, _)) = sheet_parts.iter().find(|(_, p)| p == name) {
            let root = pkg.xml_part(name).expect("worksheet").root().clone();
            sheet_items(
                *sheet,
                name,
                &root,
                &Resolve {
                    styles: &styles,
                    sst: &sst,
                    meta: meta.as_ref(),
                    is_name: &is_name,
                },
                &mut m,
                &mut base,
            );
            continue;
        }
        let key = name.clone();
        let item = if name == "[Content_Types].xml" || name.ends_with(".rels") {
            let mut t = tree(pkg.xml_part(name).expect("part").root());
            if let Tree::El { children, .. } = &mut t {
                children.retain(|c| {
                    let part = attr_of(c, "PartName").map(|p| p.trim_start_matches('/'));
                    let ty = attr_of(c, "Type").unwrap_or_default();
                    !part.is_some_and(excluded) && !(ty == REL_CALC_CHAIN || ty == REL_METADATA)
                });
            }
            format!("{t:?}")
        } else if name == "xl/workbook.xml" {
            let mut t = tree(pkg.xml_part(name).expect("part").root());
            if let Tree::El { children, .. } = &mut t {
                for c in &mut *children {
                    if el_name(c).is_some_and(|n| n.ends_with("calcPr"))
                        && let Tree::El { attrs, .. } = c
                    {
                        attrs.remove("fullCalcOnLoad");
                    }
                }
                // a `calcPr` the flag alone created is the flag's too (the
                // Journal's shadow defers it to the save, ADR-0024 R3)
                children.retain(|c| {
                    !matches!(c, Tree::El { name, attrs, children }
                        if name.ends_with("}calcPr") && attrs.is_empty() && children.is_empty())
                });
            }
            format!("{t:?}")
        } else if Some(name) == styles_part.as_ref() {
            let mut t = tree(pkg.xml_part(name).expect("part").root());
            if let StyleTable::Table(st) = &styles {
                // ADR-0039 N: `cellStyleXfs` entries compare resolved, as `cellXfs` do (a session entry's
                // font number follows the canonical order)
                drop_children(&mut t, &["numFmts", "fonts", "fills", "borders", "cellXfs", "cellStyleXfs"]);
                if let Tree::El { children, .. } = &mut t {
                    children.push(Tree::El {
                        name: "resolved-cellStyleXfs".into(),
                        attrs: BTreeMap::new(),
                        children: st.style_xfs.iter().map(|x| st.resolve_xf(x, false)).collect(),
                    });
                }
            }
            format!("{t:?}")
        } else if name == "docProps/app.xml" {
            format!("{:?}", tree(pkg.xml_part(name).expect("part").root()))
        } else {
            let b = pkg.read_part(name).expect("part");
            let mut h = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&b, &mut h);
            format!(
                "{} bytes, hash {:x}",
                b.len(),
                std::hash::Hasher::finish(&h)
            )
        };
        m.insert(key, item);
    }
    (Model(m), base)
}

/// What resolving a worksheet's references needs.
struct Resolve<'a> {
    styles: &'a StyleTable,
    sst: &'a [RawNode],
    meta: Option<&'a Meta>,
    is_name: &'a dyn Fn(&str) -> bool,
}

/// Columns as canonical maximal runs (B4): every `col` of every `cols`
/// expanded to one attribute map per column (`min`, `max` out), equal
/// neighbours merged, empty maps dropped, so that equal column properties are
/// equal however the ranges were split.
fn cols_model(root: &RawNode, styles: &StyleTable) -> Option<String> {
    let mut per: BTreeMap<u32, BTreeMap<String, String>> = BTreeMap::new();
    let mut odd: Vec<Tree> = Vec::new();
    // the largest `max` of the valid `col` so far: the next must start after it
    let mut last = 0u32;
    for cols in root.elements().filter(|e| e.name().local() == "cols") {
        for col in cols.elements().filter(|e| e.name().local() == "col") {
            let num = |a: &'static str| attr(col, a).and_then(|v| v.trim().parse::<u32>().ok());
            let (Some(min), Some(max)) = (num("min"), num("max")) else {
                odd.push(tree(col));
                continue;
            };
            if min == 0 || min > max || max > MAX_COLS || min <= last {
                odd.push(tree(col));
                continue;
            }
            last = max;
            let map: BTreeMap<String, String> = col
                .attrs()
                .iter()
                .filter(|a| !["min", "max"].contains(&a.name().local()))
                .map(|a| {
                    let v = if a.name().local() == "style" {
                        format!("{:?}", styles.resolve(a.value()))
                    } else {
                        a.value().to_owned()
                    };
                    (akey(a.name()), v)
                })
                .collect();
            for c in min..=max {
                per.insert(c, map.clone());
            }
        }
    }
    let mut runs: Vec<(u32, u32, BTreeMap<String, String>)> = Vec::new();
    for (c, map) in per {
        if map.is_empty() {
            continue;
        }
        match runs.last_mut() {
            Some((_, last, m)) if *last + 1 == c && *m == map => *last = c,
            _ => runs.push((c, c, map)),
        }
    }
    (!runs.is_empty() || !odd.is_empty()).then(|| format!("{runs:?} {odd:?}"))
}

fn sheet_items(
    sheet: usize,
    part: &str,
    root: &RawNode,
    rs: &Resolve<'_>,
    m: &mut BTreeMap<String, String>,
    base: &mut Vec<BaseCell>,
) {
    let styles = rs.styles;
    let at_of = |c: &RawNode| {
        CellIndex::parse(attr(c, "r").expect("a `c` without `r`")).expect("a cell reference")
    };
    // a sheet whose rows or cells have no `r` cannot be cell-edited
    // (`MissingReference`): its Tree stands for it
    if let Some(sd) = local(root, "sheetData")
        && sd
            .elements()
            .any(|row| attr(row, "r").is_none() || row.elements().any(|c| attr(c, "r").is_none()))
    {
        let mut t = tree(root);
        // ADR-0039 D: `cols` by content like the modelled path, since a column style may be a session `xf`
        drop_children(&mut t, &["dimension", "cols"]);
        m.insert(format!("{part}/tree"), format!("{t:?}"));
        if let Some(cols) = cols_model(root, styles) {
            m.insert(format!("{part}/cols"), cols);
        }
        return;
    }
    if let Some(sd) = local(root, "sheetData") {
        cells_and_rows(sheet, part, sd, rs, &at_of, m, base);
    }
    // the rest of the sheet: no sheetData, no dimension, no cols
    let mut rest = tree(root);
    drop_children(&mut rest, &["sheetData", "dimension", "cols"]);
    m.insert(format!("{part}/rest"), format!("{rest:?}"));
    if let Some(cols) = cols_model(root, styles) {
        m.insert(format!("{part}/cols"), cols);
    }
}

fn cells_and_rows(
    sheet: usize,
    part: &str,
    sd: &RawNode,
    rs: &Resolve<'_>,
    at_of: &dyn Fn(&RawNode) -> CellIndex,
    m: &mut BTreeMap<String, String>,
    base: &mut Vec<BaseCell>,
) {
    let (styles, sst, meta, is_name) = (rs.styles, rs.sst, rs.meta, rs.is_name);
    // shared masters and array ranges
    let mut masters: HashMap<String, (CellIndex, String)> = HashMap::new();
    let mut ranges: Vec<(CellIndex, CellIndex)> = Vec::new();
    for row in sd.elements() {
        for c in row.elements() {
            let Some(f) = local(c, "f") else { continue };
            match (attr(f, "t"), attr(f, "ref")) {
                (Some("shared"), Some(_)) => {
                    if let Some(si) = attr(f, "si") {
                        masters.insert(si.to_owned(), (at_of(c), f.text().into_owned()));
                    }
                }
                (Some("array" | "dataTable"), Some(r)) => {
                    let (a, b) = r.split_once(':').unwrap_or((r, r));
                    ranges.push((
                        CellIndex::parse(a).expect("ref"),
                        CellIndex::parse(b).expect("ref"),
                    ));
                }
                _ => {}
            }
        }
    }
    for row in sd.elements() {
        let r: u32 = attr(row, "r")
            .expect("a row without `r`")
            .parse()
            .expect("row number");
        let attrs: BTreeMap<String, String> = row
            .attrs()
            .iter()
            .filter(|a| !["r", "spans"].contains(&a.name().local()))
            .map(|a| {
                let v = if a.name().local() == "s" {
                    format!("{:?}", styles.resolve(a.value()))
                } else {
                    a.value().to_owned()
                };
                (akey(a.name()), v)
            })
            .collect();
        if !attrs.is_empty() {
            m.insert(format!("{part}/row/{r}"), format!("{attrs:?}"));
        }
        for c in row.elements() {
            let at = at_of(c);
            let f = local(c, "f");
            let formula = f.map(|f| {
                let text = f.text().into_owned();
                let own = match (attr(f, "t"), attr(f, "si")) {
                    (Some("shared"), Some(si)) if text.is_empty() => match masters.get(si) {
                        Some((mat, mtext)) => translate(
                            mtext,
                            i64::from(at.row) - i64::from(mat.row),
                            i64::from(at.col) - i64::from(mat.col),
                            is_name,
                        )
                        .unwrap_or_else(|e| format!("<untranslatable: {e}>")),
                        None => text,
                    },
                    _ => text,
                };
                let st = FormulaState::of(c).expect("a formula");
                let kind = match st.t.as_str() {
                    "normal" | "shared" => FormulaKind::Plain,
                    "array" => FormulaKind::Array(st.reference.clone().unwrap_or_default()),
                    "dataTable" => FormulaKind::DataTable {
                        reference: st.reference.clone().unwrap_or_default(),
                        dt2d: st.dt2d,
                        dtr: st.dtr,
                        del1: st.del1,
                        del2: st.del2,
                        r1: st.r1.clone(),
                        r2: st.r2.clone(),
                    },
                    other => FormulaKind::Other(other.to_owned()),
                };
                let attrs = FormulaAttrs {
                    ca: st.ca,
                    aca: st.aca,
                    bx: st.bx,
                    other: st.other,
                };
                (own, kind, attrs)
            });
            let in_range = ranges.iter().any(|(a, b)| {
                (a.row..=b.row).contains(&at.row) && (a.col..=b.col).contains(&at.col)
            });
            // a storage type P does not model (`t="d"`, an unknown `t`) or a
            // number that does not parse: the raw `t` and `v` (the Base's
            // `value` is `Empty` then, so that a revert removes the cell's content)
            let mut raw_value: Option<(Option<String>, String)> = None;
            let value = if formula.is_some() || in_range {
                Val::Cache
            } else {
                let v = local(c, "v").map(|v| v.text().into_owned());
                let mut raw = |v: String| {
                    raw_value = Some((attr(c, "t").map(str::to_owned), v));
                    Val::Empty
                };
                match (attr(c, "t"), v) {
                    (Some("inlineStr"), _) => local(c, "is").map_or(Val::Empty, str_val),
                    (_, None) => Val::Empty,
                    (Some("s"), Some(v)) => match v.trim().parse::<usize>() {
                        Ok(i) => sst
                            .get(i)
                            .map_or_else(|| panic!("sst index {v} out of range"), str_val),
                        Err(_) => raw(v),
                    },
                    (Some("str"), Some(v)) => Val::Str {
                        text: v,
                        runs: None,
                    },
                    (Some("b"), Some(v)) => match v.trim() {
                        "1" | "true" => Val::Bool(true),
                        "0" | "false" => Val::Bool(false),
                        _ => raw(v),
                    },
                    (Some("e"), Some(v)) => Val::Error(v),
                    (None | Some("n"), Some(v)) => match v.trim().parse::<f64>() {
                        Ok(n) => Val::Number(n.to_bits()),
                        Err(_) => raw(v),
                    },
                    (_, Some(v)) => raw(v),
                }
            };
            let h1_attrs: BTreeMap<String, String> = c
                .attrs()
                .iter()
                .filter(|a| !["r", "s", "t", "cm", "vm"].contains(&a.name().local()))
                .map(|a| (akey(a.name()), a.value().to_owned()))
                .collect();
            let h1_children: Vec<Tree> = c
                .elements()
                .filter(|e| !["f", "v", "is"].contains(&e.name().local()))
                .map(tree)
                .collect();
            let block = |a: &'static str, pick: fn(&Meta) -> &[Tree]| -> Option<Tree> {
                attr(c, a).map(|k| {
                    let meta = meta.unwrap_or_else(|| panic!("{a}={k} but no metadata part"));
                    meta.block(pick(meta), k, a)
                })
            };
            let cm = block("cm", |m| &m.cell);
            let vm = block("vm", |m| &m.value);
            let style = styles.resolve(attr(c, "s").unwrap_or("0"));
            let style_text = format!("{style:?}");
            let model = (
                &value,
                &raw_value,
                &formula,
                style,
                h1_attrs,
                h1_children,
                cm,
                vm,
            );
            m.insert(
                format!("{part}/cell/{},{}", at.row, at.col),
                format!("{model:?}"),
            );
            let group = in_range || f.is_some_and(|f| attr(f, "t") == Some("shared"));
            base.push(BaseCell {
                sheet,
                at,
                group,
                inline: attr(c, "t") == Some("inlineStr"),
                style: style_text,
                formula_shape: formula
                    .as_ref()
                    .map_or_default(|(_, k, a)| format!("{k:?} {a:?}")),
                value,
                raw: raw_value.clone(),
                formula: formula.map(|(t, _, _)| t),
            });
        }
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl BaseCell {
    #[doc(hidden)]
    pub fn ts_at(&self) -> CellIndex {
        self.at
    }
    #[doc(hidden)]
    pub fn ts_at_mut(&mut self) -> &mut CellIndex {
        &mut self.at
    }

    #[doc(hidden)]
    pub fn ts_formula(&self) -> &Option<String> {
        &self.formula
    }
    #[doc(hidden)]
    pub fn ts_formula_mut(&mut self) -> &mut Option<String> {
        &mut self.formula
    }

    #[doc(hidden)]
    pub fn ts_formula_shape(&self) -> &String {
        &self.formula_shape
    }
    #[doc(hidden)]
    pub fn ts_formula_shape_mut(&mut self) -> &mut String {
        &mut self.formula_shape
    }

    #[doc(hidden)]
    pub fn ts_group(&self) -> bool {
        self.group
    }
    #[doc(hidden)]
    pub fn ts_group_mut(&mut self) -> &mut bool {
        &mut self.group
    }

    #[doc(hidden)]
    pub fn ts_raw(&self) -> &Option<(Option<String>, String)> {
        &self.raw
    }
    #[doc(hidden)]
    pub fn ts_raw_mut(&mut self) -> &mut Option<(Option<String>, String)> {
        &mut self.raw
    }

    #[doc(hidden)]
    pub fn ts_sheet(&self) -> usize {
        self.sheet
    }
    #[doc(hidden)]
    pub fn ts_sheet_mut(&mut self) -> &mut usize {
        &mut self.sheet
    }

    #[doc(hidden)]
    pub fn ts_style(&self) -> &String {
        &self.style
    }
    #[doc(hidden)]
    pub fn ts_style_mut(&mut self) -> &mut String {
        &mut self.style
    }

    #[doc(hidden)]
    pub fn ts_value(&self) -> &Val {
        &self.value
    }
    #[doc(hidden)]
    pub fn ts_value_mut(&mut self) -> &mut Val {
        &mut self.value
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl BaseCell {
    #[doc(hidden)]
    #[expect(clippy::too_many_arguments)]
    pub fn ts_new(sheet: usize, at: CellIndex, value: Val, formula: Option<String>, group: bool, inline: bool, style: String, formula_shape: String, raw: Option<(Option<String>, String)>) -> Self {
        Self { sheet, at, value, formula, group, inline, style, formula_shape, raw }
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl BaseCell {
    #[doc(hidden)]
    pub fn ts_inline(&self) -> &bool {
        &self.inline
    }
    #[doc(hidden)]
    pub fn ts_inline_mut(&mut self) -> &mut bool {
        &mut self.inline
    }
}
