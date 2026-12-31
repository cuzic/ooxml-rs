//! Oracle 4 (ADR-0024 "Test oracles" 4, §9.1): the byte diff of a Journal's
//! output against its Base lies in the union of the allowed-diff rows.
//!
//! The judge is ADR-0014 §2's byte-exact oracle, `tests/common/p4.rs`,
//! included by path so the integration tests and the Journal tests share one
//! implementation. Only the rows here are Journal-specific.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use ooxml_core::{QName, RawNode, XmlDocument};

use crate::lib_journal::op::{OpInput, OpKind};
use crate::workbook::Workbook;
use crate::reference::CellIndex;

#[path = "../../../ooxml-xlsx/tests/common/p4.rs"]
pub(crate) mod p4;
#[path = "../../../ooxml-xlsx/tests/common/adr14_rows.rs"]
pub(crate) mod adr14_rows;

use p4::{Allowed, Kind, Part, Val};

/// A zip entry's name and decompressed bytes (what `p4` needs of `common`).
pub(crate) fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("a package");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).expect("an entry");
            let mut body = Vec::new();
            f.read_to_end(&mut body).expect("bytes");
            (f.name().expect("a name").into_owned(), body)
        })
        .collect()
}

pub(crate) fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    entries(bytes)
        .into_iter()
        .find(|e| e.0 == name)
        .unwrap_or_else(|| panic!("no part {name}"))
        .1
}

const fn any(path: &'static str, kind: Kind) -> Allowed {
    Allowed { part: Part::AnySheet, path, kind, only: &[] }
}

const fn named(part: &'static str, path: &'static str, kind: Kind) -> Allowed {
    Allowed { part: Part::Named(part), path, kind, only: &[] }
}

const SST: &str = "xl/sharedStrings.xml";
const STYLES: &str = "xl/styles.xml";
const COUNT: Kind = Kind::EditAttrs(&["count"]);

/// §9.1's rows for ops on cells (J1): the changed set's cells and the
/// strip set's (the `cells` list), each row and `dimension`, `calcPr` and the
/// calcChain, and the registries' appended items and counts (R4).
const ROWS: &[Allowed] = &[
    any("sheetData", Kind::Cells),
    any("sheetData", Kind::StripCells),
    any("sheetData", Kind::RowTags),
    any("dimension", Kind::EditAttrs(&["ref"])),
    p4::workbook("calcPr", Kind::Create),
    p4::workbook("calcPr", Kind::EditAttrs(&["fullCalcOnLoad"])),
    Allowed { part: Part::CalcChainRemoval, path: "", kind: Kind::Subtree, only: &[] },
    named(SST, "", Kind::EditAttrs(&["count", "uniqueCount"])),
    named(SST, "si", Kind::Create),
    named(STYLES, "numFmts", Kind::Create),
    named(STYLES, "numFmts", COUNT),
    named(STYLES, "numFmts/numFmt", Kind::Create),
    named(STYLES, "fonts", COUNT),
    named(STYLES, "fonts/font", Kind::Create),
    named(STYLES, "fills", COUNT),
    named(STYLES, "fills/fill", Kind::Create),
    named(STYLES, "borders", COUNT),
    named(STYLES, "borders/border", Kind::Create),
    named(STYLES, "cellXfs", COUNT),
    named(STYLES, "cellXfs/xf", Kind::Create),
];

const CT: &str = "[Content_Types].xml";
const WB_RELS: &str = "xl/_rels/workbook.xml.rels";

const fn prefix(p: &'static str) -> Allowed {
    Allowed { part: Part::Prefix(p), path: "", kind: Kind::Subtree, only: &[] }
}

const fn on_sheet(path: &'static str, kind: Kind) -> Allowed {
    Allowed { part: Part::Sheet, path, kind, only: &[] }
}

const fn prefixed(p: &'static str) -> Allowed {
    prefix(p)
}

const fn rel_row(path: &'static str, part: Part, only: &'static [(&'static str, Val)]) -> Allowed {
    Allowed { part, path, kind: Kind::Subtree, only }
}

const fn ct_override(only: &'static [(&'static str, Val)]) -> Allowed {
    Allowed { part: Part::Named(CT), path: "Override", kind: Kind::Subtree, only }
}

const fn ct_default(only: &'static [(&'static str, Val)]) -> Allowed {
    Allowed { part: Part::Named(CT), path: "Default", kind: Kind::Subtree, only }
}

/// The sheet's relationships part may be created, for relationships of one
/// `Type` (J2e, PR #257 round 2 m1: the row used to allow any relationship).
const fn rels_may_appear(only: &'static [(&'static str, Val)]) -> Allowed {
    Allowed { part: Part::SheetRels, path: "Relationship", kind: Kind::Create, only }
}

const T_COMMENTS: &[(&str, Val)] = &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments"))];
const T_VML: &[(&str, Val)] = &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing"))];
const T_DRAWING: &[(&str, Val)] = &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing"))];
const T_HYPERLINK: &[(&str, Val)] = &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"))];
const T_TABLE: &[(&str, Val)] = &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/table"))];

// Each family names what it may add or change: its parts by name, its
// relationships by `Type`, its content types by `PartName` or `Extension`, and
// the sheet elements that point at them. Nothing else (the workbook's other
// relationships, another part's override) may change under it (round 1, m3).

const SPARKLINES: &[Allowed] = &[
    on_sheet("", Kind::EditAttrs(&["xmlns:x14", "xmlns:xm", "xmlns:mc", "mc:Ignorable"])),
    on_sheet("extLst", Kind::Container),
    on_sheet("extLst/ext", Kind::Create),
];

const NOTES: &[Allowed] = &[
    prefixed("xl/comments"),
    prefixed("xl/drawings/vmlDrawing"),
    on_sheet("legacyDrawing", Kind::Subtree),
    rels_may_appear(T_COMMENTS),
    rels_may_appear(T_VML),
    rel_row("Relationship", Part::SheetRels, &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments"))]),
    rel_row("Relationship", Part::SheetRels, &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing"))]),
    ct_override(&[("PartName", Val::StartsWith("/xl/comments"))]),
    ct_default(&[("Extension", Val::Is("vml"))]),
];

/// A threaded comment's removal also touches the threaded part and the persons part.
const THREADS: &[Allowed] = &[
    prefixed("xl/threadedComments/"),
    prefixed("xl/persons/"),
    rel_row("Relationship", Part::SheetRels, &[("Type", Val::Is("http://schemas.microsoft.com/office/2017/10/relationships/threadedComment"))]),
    rel_row("Relationship", Part::Named(WB_RELS), &[("Type", Val::Is("http://schemas.microsoft.com/office/2017/10/relationships/person"))]),
    ct_override(&[("PartName", Val::StartsWith("/xl/threadedComments/"))]),
    ct_override(&[("PartName", Val::StartsWith("/xl/persons/"))]),
];

const IMAGES: &[Allowed] = &[
    prefixed("xl/media/"),
    prefixed("xl/drawings/drawing"),
    prefixed("xl/drawings/_rels/drawing"),
    on_sheet("drawing", Kind::Subtree),
    rels_may_appear(T_DRAWING),
    rel_row("Relationship", Part::SheetRels, &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing"))]),
    ct_override(&[("PartName", Val::StartsWith("/xl/drawings/drawing"))]),
    ct_default(&[("Extension", Val::Is("png"))]),
    ct_default(&[("Extension", Val::Is("jpeg"))]),
    ct_default(&[("Extension", Val::Is("gif"))]),
];

/// Cell writes (a table's header, a note's anchor cell removal) may drop the
/// calcChain (ADR-0003 §7), which a part op's own content-type and relationship
/// rows would otherwise hide from the calcChain special case.
const CALC_CHAIN: &[Allowed] = &[
    ct_override(&[("PartName", Val::Is("/xl/calcChain.xml"))]),
    rel_row("Relationship", Part::Named(WB_RELS), &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain"))]),
];

const TABLES: &[Allowed] = &[
    prefixed("xl/tables/"),
    on_sheet("tableParts", Kind::Container),
    on_sheet("tableParts/tablePart", Kind::Subtree),
    rels_may_appear(T_TABLE),
    rel_row("Relationship", Part::SheetRels, &[("Type", Val::Is("http://schemas.openxmlformats.org/officeDocument/2006/relationships/table"))]),
    ct_override(&[("PartName", Val::StartsWith("/xl/tables/"))]),
];

/// What a Base says about its cells.
#[derive(Debug, Default)]
pub(crate) struct BaseScan {
    /// Formula cells and the cells of a `ref` range (array and shared
    /// members), by (sheet index, A1): the cells a strip may reach.
    pub(crate) strip_candidates: Vec<(usize, String)>,
    /// The `ref` ranges of formulas (a hand-off rewrites its group), by sheet.
    pub(crate) ranges: Vec<(usize, CellIndex, CellIndex)>,
    /// `c/@s` by (sheet index, A1) for cells that carry one.
    pub(crate) s: HashMap<(usize, String), u32>,
    /// The number of worksheets.
    pub(crate) sheets: usize,
    /// Each sheet's `dimension` range.
    pub(crate) dimension: HashMap<usize, (CellIndex, CellIndex)>,
}

fn attr<'n>(n: &'n RawNode, name: &'static str) -> Option<&'n str> {
    n.attr(QName::new("", name))
}

/// `A1` or `A1:B2` as a corner pair.
pub(crate) fn parse_range(t: &str) -> Option<(CellIndex, CellIndex)> {
    let (a, b) = t.split_once(':').unwrap_or((t, t));
    Some((CellIndex::parse(a).ok()?, CellIndex::parse(b).ok()?))
}

/// The part name of sheet `i` in the fixtures (`sheet1.xml` is sheet 0).
pub(crate) fn sheet_part(i: usize) -> String {
    format!("xl/worksheets/sheet{}.xml", i + 1)
}

pub(crate) fn scan_base(base: &[u8]) -> BaseScan {
    let mut out = BaseScan::default();
    for (name, body) in entries(base) {
        let Some(n) = name
            .strip_prefix("xl/worksheets/sheet")
            .and_then(|r| r.strip_suffix(".xml"))
            .and_then(|r| r.parse::<usize>().ok())
        else {
            continue;
        };
        let sheet = n - 1;
        out.sheets = out.sheets.max(n);
        let doc = XmlDocument::parse(&body).expect("a worksheet");
        if let Some(d) = doc.root().elements().find(|e| e.name().local() == "dimension")
            && let Some(r) = attr(d, "ref").and_then(parse_range)
        {
            out.dimension.insert(sheet, r);
        }
        let Some(data) = doc.root().elements().find(|e| e.name().local() == "sheetData") else {
            continue;
        };
        for c in data.elements().flat_map(RawNode::elements) {
            let Some(r) = attr(c, "r") else { continue };
            if let Some(s) = attr(c, "s").and_then(|s| s.parse().ok()) {
                out.s.insert((sheet, r.to_owned()), s);
            }
            for f in c.elements().filter(|e| e.name().local() == "f") {
                out.strip_candidates.push((sheet, r.to_owned()));
                if let Some((a, b)) = attr(f, "ref").and_then(parse_range) {
                    out.ranges.push((sheet, a, b));
                    for row in a.row..=b.row {
                        for col in a.col..=b.col {
                            out.strip_candidates.push((sheet, CellIndex { row, col }.to_string()));
                        }
                    }
                }
            }
        }
    }
    out
}

/// What the case's ops allow (computed from the op list, not from the Journal).
#[derive(Debug, Default)]
pub(crate) struct Expected {
    /// Every cell an op names (a barrier op's targets included), by (sheet,
    /// A1), plus the cells of a formula group a named cell belongs to (a
    /// hand-off rewrites the group).
    pub(crate) named: Vec<(usize, String)>,
    /// R3's strip set, computed on the Base: the transitive dependents of the
    /// cells ops write, and the named cells themselves.
    pub(crate) strippable: Vec<(usize, String)>,
    /// The 1-based rows row-property ops name (`Sheet1`).
    pub(crate) rows: Vec<u32>,
    /// The sheet-level elements row, column and barrier ops are entitled to
    /// change on `Sheet1`, and the registry parts' (`dxfs`).
    pub(crate) extra: Vec<Allowed>,
    /// The 1-based `min..=max` column ranges column ops name: every other
    /// Base `col` stays byte-identical.
    pub(crate) col_ranges: Vec<(u32, u32)>,
}

/// A range text and whether the op adds (else removes) its element.
type Ranged = (String, bool);

/// `[(attr, v)]` as a row selector (leaked: test code, a few bytes per case).
fn sel(attr: &'static str, v: &str) -> &'static [(&'static str, Val)] {
    let v: &'static str = Box::leak(v.to_owned().into_boxed_str());
    Box::leak(Box::new([(attr, Val::Is(v))]))
}

/// The rows for the children of one element family, one per range text
/// (`attr` is `ref` or `sqref`): only that child may be created (`add`),
/// removed (`rm`) or, for both, changed.
fn per_range(x: &mut Vec<Allowed>, path: &'static str, attr: &'static str, ops: &[(String, bool)]) {
    let mut seen: Vec<&str> = Vec::new();
    for (r, _) in ops {
        if seen.contains(&r.as_str()) {
            continue;
        }
        seen.push(r);
        let add = ops.iter().any(|(q, a)| q == r && *a);
        let rm = ops.iter().any(|(q, a)| q == r && !*a);
        let kind = match (add, rm) {
            (true, false) => Kind::Create,
            (false, true) => Kind::Remove,
            _ => Kind::Subtree,
        };
        x.push(Allowed { part: Part::Sheet, path, kind, only: sel(attr, r) });
    }
}

/// A parent element of a family: created (add only), removed (remove only)
/// or, when both happen, its tags may change.
fn parent(x: &mut Vec<Allowed>, path: &'static str, ops: &[(String, bool)]) {
    let (add, rm) = (ops.iter().any(|o| o.1), ops.iter().any(|o| !o.1));
    let kind = match (add, rm) {
        (true, false) => Kind::Create,
        (false, true) => Kind::Remove,
        (true, true) => Kind::Container,
        (false, false) => return,
    };
    x.push(Allowed { part: Part::Sheet, path, kind, only: &[] });
}

/// The cells `ops` name and the rows they are entitled to, from the ops
/// alone and the Base's formulas (`wb`, opened from the Base).
pub(crate) fn expected(wb: &mut Workbook, base: &BaseScan, ops: &[&OpInput]) -> Expected {
    use crate::lib_journal::op::BarrierCall as B;
    let mut e = Expected::default();
    let mut seeds: Vec<(usize, CellIndex)> = Vec::new();
    let add = |e: &mut Expected, sheet: usize, at: CellIndex| {
        let a1 = at.to_string();
        if !e.named.contains(&(sheet, a1.clone())) {
            e.named.push((sheet, a1));
        }
        for (s, a, b) in &base.ranges {
            if *s == sheet && (a.row..=b.row).contains(&at.row) && (a.col..=b.col).contains(&at.col) {
                for row in a.row..=b.row {
                    for col in a.col..=b.col {
                        let k = (sheet, CellIndex { row, col }.to_string());
                        if !e.named.contains(&k) {
                            e.named.push(k);
                        }
                    }
                }
            }
        }
    };
    // what each kind of op on `Sheet1` reaches
    let (mut merges, mut links, mut dvs): (Vec<Ranged>, Vec<Ranged>, Vec<Ranged>) =
        (Vec::new(), Vec::new(), Vec::new());
    let (mut cf_add, mut cf_first, mut cf_append): (bool, bool, Vec<String>) = (false, false, Vec::new());
    let (mut af_set, mut af_rm, mut dxf) = (false, false, false);
    let (mut cols, mut outline) = (false, false);
    let (mut panes, mut view, mut view_display, mut breaks) = (false, false, false, false);
    let mut tab_color = false;
    let mut page_setup = false; // ADR-0039 M2 L
    let mut named_style = false; // ADR-0039 N
    let mut active = false;
    let mut state: Vec<usize> = Vec::new();
    let (mut spark, mut notes, mut threads, mut images, mut tables) = (false, false, false, false, false);
    let (mut prot, mut unprot, mut wprot, mut wunprot) = (false, false, false, false);
    for op in ops {
        match &op.ts_kind() {
            OpKind::Cell { at, .. } => {
                add(&mut e, op.ts_sheet(), *at);
                seeds.push((op.ts_sheet(), *at));
            }
            OpKind::WriteCells { cells, .. } => {
                for (at, _) in cells {
                    add(&mut e, op.ts_sheet(), *at);
                    seeds.push((op.ts_sheet(), *at));
                }
            }
            OpKind::Row { row, call } => {
                assert_eq!(op.ts_sheet(), 0, "oracle 4 allows row ops on Sheet1 only");
                e.rows.push(row + 1);
                outline |= matches!(call, crate::lib_journal::op::RowCall::Outline(_));
            }
            OpKind::Cols { first, last, call } => {
                assert_eq!(op.ts_sheet(), 0, "oracle 4 allows column ops on Sheet1 only");
                cols = true;
                e.col_ranges.push((first + 1, last + 1));
                outline |= matches!(call, crate::lib_journal::op::ColCall::Outline(_));
            }
            OpKind::Structural { .. } | OpKind::Splice { .. } | OpKind::Sheet(_) | OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } => panic!("oracle 4's allowed set has no structural op or splice yet (J2e)"),
            OpKind::Barrier { range, call } => {
                if !call.workbook_scoped() && !matches!(call, B::SetSheetState(_) | B::SetActiveSheet) {
                    assert_eq!(op.ts_sheet(), 0, "oracle 4 allows barrier ops on Sheet1 only");
                }
                let text = range.clone().unwrap_or_default();
                let parsed = range.as_deref().and_then(|t| crate::CellRange::parse(t).ok());
                match call {
                    B::Merge => merges.push((text, true)),
                    B::MergeClearing => {
                        merges.push((text, true));
                        if let Some(r) = parsed {
                            for row in r.first.row..=r.last.row {
                                for col in r.first.col..=r.last.col {
                                    let at = CellIndex { row, col };
                                    if at != r.first {
                                        add(&mut e, op.ts_sheet(), at);
                                        seeds.push((op.ts_sheet(), at));
                                    }
                                }
                            }
                        }
                    }
                    B::Unmerge => merges.push((text, false)),
                    B::SetHyperlink(_, opts) => {
                        links.push((text, true));
                        if opts.text.is_some()
                            && let Some(r) = parsed
                        {
                            add(&mut e, op.ts_sheet(), r.first);
                            seeds.push((op.ts_sheet(), r.first));
                        }
                    }
                    B::RemoveHyperlink => links.push((text, false)),
                    B::AddValidation(_) => dvs.push((text, true)),
                    B::RemoveValidation => dvs.push((text, false)),
                    B::AddConditionalFormat(_, mode) => match mode {
                        crate::lib_journal::op::CfMode::Add => cf_add = true,
                        crate::lib_journal::op::CfMode::First => cf_first = true,
                        crate::lib_journal::op::CfMode::Append => cf_append.push(text),
                    },
                    B::SetAutofilter => af_set = true,
                    B::RemoveAutofilter => af_rm = true,
                    B::AddDxf(_) => dxf = true,
                    B::AddRowBreak(_) | B::AddRowBreakSpan(..) | B::AddColBreak(_) => breaks = true,
                    B::FreezePanes(..) | B::SplitPanes(..) | B::Unfreeze | B::ViewSelection(..) => panes = true,
                    B::Zoom(_) | B::ShowGridlines(_) | B::RightToLeft(_) => view = true,
                    B::ViewDisplay(..) => view_display = true,
                    B::SetSheetState(_) => state.push(op.ts_sheet()),
                    B::SetActiveSheet => active = true,
                    B::ProtectSheet(_) => prot = true,
                    B::UnprotectSheet => unprot = true,
                    B::ProtectWorkbook(_) => wprot = true,
                    B::UnprotectWorkbook => wunprot = true,
                    // The part-writing ops (J1g): each adds, changes or removes
                    // other parts and their relationships, judged by prefix (the
                    // parts' own bytes are P's business) plus the sheet-level
                    // elements that point at them.
                    B::AddSparklines(_) => spark = true,
                    B::AddNote(_) | B::SetNoteText(_) | B::RemoveNote => notes = true,
                    B::RemoveCommentThread => threads = true,
                    B::InsertImage(..) | B::RemoveImage(_) => images = true,
                    B::AddTable(t) => {
                        tables = true;
                        for at in t.write_candidates() {
                            add(&mut e, op.ts_sheet(), at);
                            seeds.push((op.ts_sheet(), at));
                        }
                    }
                    B::RemoveTable(_) | B::SetTableStyle(..) | B::SetTableFilterButton(..) => tables = true,
                    B::SetTabColor(_) => tab_color = true,
                    B::PageSetup(_) => page_setup = true,
                    B::AddNamedStyle(_) => named_style = true,
                    B::Unsupported(_) => panic!("oracle 4 does not cover {call:?}"),
                }
            }
        }
    }
    // R3's strip set: the dependents of every cell an op writes, on the Base
    let names: Vec<String> = wb.sheet_names().map(str::to_owned).collect();
    e.strippable = e.named.clone();
    let mut deps = Vec::new();
    for (sheet, at) in &seeds {
        for (name, at) in wb.dependents(&names[*sheet], *at).unwrap_or_default() {
            if let Some(i) = names.iter().position(|n| *n == name) {
                deps.push((i, at.to_string()));
            }
        }
    }
    for d in deps {
        if !e.strippable.contains(&d) {
            e.strippable.push(d);
        }
    }
    // sheet-level rows: ADR-0014 §2's, one family per kind of op, children
    // narrowed to the range text the op gave
    let sheet = |path, kind| Allowed { part: Part::Sheet, path, kind, only: &[] };
    let mut x: Vec<Allowed> = Vec::new();
    if !merges.is_empty() {
        x.push(sheet("mergeCells", Kind::Container));
        per_range(&mut x, "mergeCells/mergeCell", "ref", &merges);
    }
    if !links.is_empty() {
        parent(&mut x, "hyperlinks", &links);
        per_range(&mut x, "hyperlinks/hyperlink", "ref", &links);
        if links.iter().any(|l| l.1) {
            // PR #270 round 1 m4: an external link's relationship, by `Type`
            x.push(rels_may_appear(T_HYPERLINK));
        }
    }
    if !dvs.is_empty() {
        parent(&mut x, "dataValidations", &dvs);
        x.push(sheet("dataValidations", Kind::EditAttrs(&["count"])));
        per_range(&mut x, "dataValidations/dataValidation", "sqref", &dvs);
        if dvs.iter().any(|d| !d.1) {
            x.extend_from_slice(&adr14_rows::REMOVE_VALIDATION[3..]); // the x14 `extLst` rows
        }
    }
    if cf_add || cf_first {
        x.extend_from_slice(if cf_first { adr14_rows::ADD_CF_FIRST } else { adr14_rows::ADD_CF });
    }
    for sq in &cf_append {
        // a rule appended to the last block on that range
        x.push(Allowed { part: Part::Sheet, path: "conditionalFormatting", kind: Kind::Content, only: sel("sqref", sq) });
    }
    if af_set || af_rm {
        if af_set && af_rm {
            x.push(sheet("autoFilter", Kind::Subtree));
        } else if af_set {
            x.push(sheet("autoFilter", Kind::EditAttrs(&["ref"])));
            x.push(sheet("autoFilter", Kind::Create));
        } else {
            x.push(sheet("autoFilter", Kind::Remove));
        }
        x.push(sheet("sheetPr", Kind::EditAttrs(&["filterMode"])));
    }
    if af_set {
        x.push(p4::workbook("definedNames", Kind::Container));
        x.push(p4::workbook("definedNames/definedName", Kind::Create).only(adr14_rows::FILTER_DB));
        x.push(p4::workbook("definedNames/definedName", Kind::EditAttrs(&["hidden"])).only(adr14_rows::FILTER_DB));
        x.push(p4::workbook("definedNames/definedName", Kind::Content).only(adr14_rows::FILTER_DB));
    }
    if cols {
        x.extend_from_slice(adr14_rows::COLUMNS);
    }
    if outline {
        x.push(sheet("sheetFormatPr", Kind::Create));
        x.push(sheet("sheetFormatPr", Kind::EditAttrs(&["outlineLevelRow", "outlineLevelCol"])));
    }
    if breaks {
        x.extend_from_slice(adr14_rows::BREAKS);
    }
    if panes {
        x.extend_from_slice(adr14_rows::PANES);
    }
    if view {
        x.extend_from_slice(adr14_rows::VIEW_ATTRS);
    }
    if view_display {
        x.push(sheet("sheetViews", Kind::Create));
        x.push(sheet("sheetViews/sheetView", Kind::Create).only(adr14_rows::VIEW0));
        x.push(
            sheet(
                "sheetViews/sheetView",
                Kind::EditAttrs(&["zoomScaleNormal", "showRuler", "showRowColHeaders", "tabSelected", "view"]),
            )
            .only(adr14_rows::VIEW0),
        );
    }
    if !state.is_empty() {
        // only the `state` of the sheets the ops name
        let names: Vec<String> = wb.sheet_names().map(str::to_owned).collect();
        for i in &state {
            x.push(p4::workbook("sheets/sheet", Kind::EditAttrs(&["state"])).only(sel("name", &names[*i])));
        }
        // hiding the active sheet moves the active tab
        x.push(p4::workbook("bookViews/workbookView", Kind::EditAttrs(&["activeTab", "firstSheet"])));
        // and the selected tab of every sheet's view
        x.push(any("sheetViews/sheetView", Kind::EditAttrs(&["tabSelected"])));
    }
    if active {
        x.push(p4::workbook("bookViews", Kind::Create));
        x.push(p4::workbook("bookViews/workbookView", Kind::Create));
        x.push(p4::workbook("bookViews/workbookView", Kind::EditAttrs(&["activeTab"])));
        x.push(any("sheetViews/sheetView", Kind::EditAttrs(&["tabSelected"])));
    }
    if tab_color {
        // ADR-0031 T: `sheetPr/tabColor` (and the `sheetPr` it may create)
        x.push(sheet("sheetPr", Kind::Create));
        x.push(sheet("sheetPr/tabColor", Kind::Subtree));
    }
    if page_setup {
        x.extend_from_slice(adr14_rows::PAGE_SETUP);
    }
    if prot && unprot {
        x.push(sheet("sheetProtection", Kind::Subtree));
    } else if prot {
        x.extend_from_slice(adr14_rows::PROTECT_SHEET);
    } else if unprot {
        x.extend_from_slice(adr14_rows::UNPROTECT_SHEET);
    }
    if wprot && wunprot {
        x.push(p4::workbook("workbookProtection", Kind::Subtree));
    } else if wprot {
        x.extend_from_slice(adr14_rows::PROTECT_WORKBOOK);
    } else if wunprot {
        x.push(p4::workbook("workbookProtection", Kind::Remove));
    }
    if spark {
        x.extend_from_slice(SPARKLINES);
    }
    if spark || notes || threads || images || tables {
        x.extend_from_slice(CALC_CHAIN);
    }
    if notes {
        x.extend_from_slice(NOTES);
    }
    if threads {
        x.extend_from_slice(THREADS);
        x.extend_from_slice(NOTES);
    }
    if images {
        x.extend_from_slice(IMAGES);
    }
    if tables {
        x.extend_from_slice(TABLES);
    }
    if named_style {
        // ADR-0039 N: appended to `cellStyleXfs` and `cellStyles`, counts updated
        x.push(named(STYLES, "cellStyleXfs", COUNT));
        x.push(named(STYLES, "cellStyleXfs/xf", Kind::Create));
        x.push(named(STYLES, "cellStyles", COUNT));
        x.push(named(STYLES, "cellStyles/cellStyle", Kind::Create));
    }
    if dxf || cf_add || cf_first || !cf_append.is_empty() {
        // `dxfs` is append-only
        x.push(named(STYLES, "dxfs", COUNT));
        x.push(named(STYLES, "dxfs/dxf", Kind::Create));
    }
    e.extra = x;
    e
}

/// Oracle 4: `Ok` iff the diff of `out` against `base` lies in §9.1's rows.
/// Per sheet: the `changed` cells (the Journal's changed set, which must lie
/// in what the ops `expect`) may change and so may their rows; R3's strip set
/// (the dependents of the written cells on the Base) may only lose its cached
/// result; row, column and barrier ops add their elements; `dimension` is the Base's grown to the changed cells;
/// everything else is byte-identical.
pub(crate) fn locality(
    base: &[u8],
    out: &[u8],
    changed: &[(usize, String)],
    expect: &Expected,
) -> Result<(), String> {
    let scan = scan_base(base);
    if let Some(c) = changed.iter().find(|c| !expect.named.contains(c)) {
        return Err(format!("the changed set holds {c:?}, which no op names"));
    }
    let mut cells: Vec<String> = Vec::new();
    for (sheet, a1) in changed {
        let part = sheet_part(*sheet);
        cells.push(format!("{part}!{a1}"));
        let row = CellIndex::parse(a1).expect("an A1 ref").row + 1;
        cells.push(format!("{part}!#{row}"));
    }
    for row in &expect.rows {
        cells.push(format!("{}!#{row}", sheet_part(0)));
    }
    for (sheet, a1) in &expect.strippable {
        if !changed.contains(&(*sheet, a1.clone())) {
            cells.push(format!("{}!~{a1}", sheet_part(*sheet)));
        }
    }
    let rows: Vec<Allowed> = ROWS.iter().copied().chain(expect.extra.iter().copied()).collect();
    p4::check(base, out, &sheet_part(0), &rows, &cells)?;
    // a `col` no column op overlaps stays byte-identical
    if !expect.col_ranges.is_empty() {
        let text = |b: &[u8]| String::from_utf8_lossy(&part(b, &sheet_part(0))).into_owned();
        let (tb, to) = (text(base), text(out));
        for col in tb.split("<col ").skip(1) {
            let Some(tag) = col.split("/>").next() else { continue };
            let num = |k: &str| {
                tag.split_once(&format!("{k}=\""))
                    .and_then(|(_, r)| r.split_once('"'))
                    .and_then(|(v, _)| v.parse::<u32>().ok())
            };
            let (Some(min), Some(max)) = (num("min"), num("max")) else { continue };
            let touched = expect.col_ranges.iter().any(|(a, b)| min <= *b && *a <= max);
            if !touched && !to.contains(&format!("<col {tag}/>")) {
                return Err(format!("the untouched column <col {tag}/> of the Base changed or is gone"));
            }
        }
    }
    // `dimension`: the Base's range grown to the changed cells
    for (sheet, (a, b)) in &scan.dimension {
        let text = String::from_utf8_lossy(&part(out, &sheet_part(*sheet))).into_owned();
        let Some(got) = text
            .split_once("<dimension ref=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .and_then(|(r, _)| parse_range(r))
        else {
            continue;
        };
        let (mut lo, mut hi) = (*a, *b);
        for (s, a1) in changed.iter().filter(|(s, _)| s == sheet) {
            let at = CellIndex::parse(a1).expect("an A1 ref");
            let _ = s;
            (lo.row, lo.col) = (lo.row.min(at.row), lo.col.min(at.col));
            (hi.row, hi.col) = (hi.row.max(at.row), hi.col.max(at.col));
        }
        if (got.0.row, got.0.col, got.1.row, got.1.col) != (lo.row, lo.col, hi.row, hi.col) {
            return Err(format!(
                "sheet {sheet}: dimension is {}:{}, the Base's grown to the changed set is {lo}:{hi}",
                got.0, got.1
            ));
        }
    }
    Ok(())
}
