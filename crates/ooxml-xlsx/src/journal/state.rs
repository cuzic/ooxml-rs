//! Cell state equality (ADR-0024 §4.4): what "back in its snapshot state"
//! compares, on C8's typed reads (`cell_state.rs`) where they are
//! equivalent. Three raw reads remain (C8 follow-ups): the plain text of a
//! string item, `cm`/`vm`, and a value's literal.

use std::collections::BTreeMap;

use ooxml_core::{QName, RawItem, RawNode};

use crate::cell_state::{FormulaState, RichRun, StringState};
use crate::formula::translate::translate;
use crate::error::Result;
use crate::reference::CellIndex;
use crate::workbook::{REL_SHARED_STRINGS, Workbook};

/// Order-insensitive attributes, element children in order, text;
/// whitespace-only text between elements dropped; spans and dirty flags ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// Resolved style comparisons for one R3 read of the shadow. A structural
/// edit can discard the style registry's cache, so read its current part
/// on demand and reuse that document for the remaining pairs.
#[derive(Default)]
pub(super) struct StyleComparison {
    pairs: std::collections::HashMap<(u32, u32), bool>,
    part: std::cell::OnceCell<Option<String>>,
    uncached: std::cell::OnceCell<Option<ooxml_core::XmlDocument>>,
}

impl StyleComparison {
    pub(super) fn equivalent(&mut self, wb: &Workbook, a: u32, b: u32) -> bool {
        let key = (a.min(b), a.max(b));
        *self.pairs.entry(key).or_insert_with(|| {
            let part = self.part.get_or_init(|| {
                wb.registries.styles.as_ref().map(|r| r.part.clone())
                    .or_else(|| crate::registry::styles::styles_part(wb).ok().flatten())
            });
            let Some(part) = part.as_deref() else {
                return false;
            };
            let doc = wb.pkg.parsed_part(part).or_else(|| {
                self.uncached.get_or_init(|| wb.pkg.parse_part(part).ok()).as_ref()
            });
            // Unresolved fields keep the style seed conservatively.
            doc.is_some_and(|doc| {
                let root = doc.root();
                resolve_cell_xf(root, a)
                    .zip(resolve_cell_xf(root, b))
                    .is_some_and(|(a, b)| a == b)
            })
        })
    }
}

#[derive(PartialEq, Eq)]
enum CalcNumberFormat<'a> {
    Builtin(u32),
    Custom(&'a str),
}

#[derive(PartialEq, Eq)]
struct CalcXf<'a> {
    value: Tree,
    number_format: CalcNumberFormat<'a>,
    components: [Option<Tree>; 3],
}

#[derive(PartialEq, Eq)]
struct CalcCellXf<'a> {
    cell: CalcXf<'a>,
    named_xf: Option<CalcXf<'a>>,
    name: Option<&'a str>,
}

// A section can be absent, but an AlternateContent entry makes its
// indexing ambiguous and prevents us from proving equality.
fn style_section<'a>(root: &'a RawNode, local: &'static str) -> Option<Option<&'a RawNode>> {
    let ac = ooxml_core::name::MC_ALTERNATE_CONTENT;
    if root.elements().any(|node| node.is(ac)) {
        return None;
    }
    let section = root.elements().find(|node| node.is(QName::new(crate::SML_NS, local)));
    if section.is_some_and(|section| section.elements().any(|node| node.is(ac))) {
        return None;
    }
    Some(section)
}

fn style_entry<'a>(root: &'a RawNode, section: &'static str, index: u32) -> Option<Option<&'a RawNode>> {
    match style_section(root, section)? {
        Some(section) => section.elements().nth(index as usize).map(Some),
        None => (index == 0).then_some(None),
    }
}

fn style_id(node: &RawNode, name: &'static str) -> Option<u32> {
    node.attr(QName::new("", name)).map_or(Some(0), |value| value.trim().parse().ok())
}

fn resolve_calc_xf<'a>(root: &'a RawNode, xf: &RawNode, cell: bool) -> Option<CalcXf<'a>> {
    let mut value = tree(xf);
    let Tree::El { attrs, .. } = &mut value else {
        return None;
    };
    let num = style_id(xf, "numFmtId")?;
    let custom = style_section(root, "numFmts")?
        .and_then(|section| section.elements().filter(|n| style_id(n, "numFmtId") == Some(num)).last());
    let number_format = match custom {
        Some(n) => CalcNumberFormat::Custom(n.attr(QName::new("", "formatCode"))?),
        None if num < 164 => CalcNumberFormat::Builtin(num),
        None => return None,
    };
    attrs.remove("numFmtId");
    if cell {
        attrs.remove("xfId");
    }
    let mut components = [None, None, None];
    for (out, (attr, section)) in components.iter_mut().zip([
        ("fontId", "fonts"), ("fillId", "fills"), ("borderId", "borders"),
    ]) {
        *out = style_entry(root, section, style_id(xf, attr)?)?.map(tree);
        attrs.remove(attr);
    }
    Some(CalcXf { value, number_format, components })
}

fn resolve_cell_xf(root: &RawNode, index: u32) -> Option<CalcCellXf<'_>> {
    let xf = style_entry(root, "cellXfs", index)??;
    let parent = style_id(xf, "xfId")?;
    let named_xf = match style_entry(root, "cellStyleXfs", parent)? {
        Some(xf) => Some(resolve_calc_xf(root, xf, false)?),
        None => None,
    };
    let name = style_section(root, "cellStyles")?
        .and_then(|section| section.elements().find(|node| style_id(node, "xfId") == Some(parent)))
        .and_then(|node| node.attr(QName::new("", "name")));
    Some(CalcCellXf { cell: resolve_calc_xf(root, xf, true)?, named_xf, name })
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
        let root = doc.root();
        assert!(resolve_cell_xf(root, 0).is_some());
        assert!(resolve_cell_xf(root, 0) == resolve_cell_xf(root, 1));
        assert!(resolve_cell_xf(root, 0) != resolve_cell_xf(root, 2));
        assert!(resolve_cell_xf(root, 3).is_none());
    }

    #[test]
    fn calc_xfs_resolve_number_format_codes_and_named_styles() {
        let doc = style_document(r#"<numFmts><numFmt numFmtId="164" formatCode="0.0"/><numFmt numFmtId="165" formatCode="0.0"/></numFmts><cellStyleXfs><xf/><xf/></cellStyleXfs><cellXfs><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="165" xfId="1"/></cellXfs><cellStyles><cellStyle xfId="0" name="One"/><cellStyle xfId="1" name="Two"/></cellStyles>"#);
        let root = doc.root();
        let first = resolve_cell_xf(root, 0).unwrap();
        assert!(Some(first) == resolve_cell_xf(root, 1));
        assert!(resolve_cell_xf(root, 1) != resolve_cell_xf(root, 2));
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
            assert!(resolve_cell_xf(doc.root(), 0).is_none(), "{xml}");
        }
    }

    fn style_document(content: &str) -> ooxml_core::XmlDocument {
        let xml = format!(
            r#"<styleSheet xmlns="{}" xmlns:mc="{}">{content}</styleSheet>"#,
            crate::SML_NS, ooxml_core::name::MC_NS,
        );
        ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap()
    }
}
