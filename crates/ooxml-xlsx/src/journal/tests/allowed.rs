//! Oracle 4 (ADR-0024 "Test oracles" 4, §9.1): the byte diff of a Journal's
//! output against its Base lies in the union of the allowed-diff rows.
//!
//! The judge is ADR-0014 §2's byte-exact oracle, `tests/common/p4.rs`,
//! included by path so the integration tests and the Journal tests share one
//! implementation. Only the rows here are Journal-specific.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use ooxml_core::{QName, RawNode, XmlDocument};

use crate::journal::op::{OpInput, OpKind};
use crate::workbook::Workbook;
use crate::reference::CellIndex;

#[path = "../../../tests/common/p4.rs"]
pub(crate) mod p4;

use p4::{Allowed, Kind, Part};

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
}

/// An element's row for the ops that only add (`Create`), only remove
/// (`Remove`) or both (`Subtree`).
fn add_remove(path: &'static str, add: bool, remove: bool) -> Option<Allowed> {
    let kind = match (add, remove) {
        (false, false) => return None,
        (true, false) => Kind::Create,
        (false, true) => Kind::Remove,
        (true, true) => Kind::Subtree,
    };
    Some(Allowed { part: Part::Sheet, path, kind, only: &[] })
}

const FILTER_DB: &[(&str, p4::Val)] = &[("name", p4::Val::Is("_xlnm._FilterDatabase")), ("localSheetId", p4::Val::ThisSheet)];

/// The cells `ops` name and the rows they are entitled to, from the ops
/// alone and the Base's formulas (`wb`, opened from the Base).
pub(crate) fn expected(wb: &mut Workbook, base: &BaseScan, ops: &[&OpInput]) -> Expected {
    use crate::journal::op::BarrierCall as B;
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
    // which elements of Sheet1 each kind of barrier op reaches
    let (mut merge_add, mut merge_rm, mut link_add, mut link_rm) = (false, false, false, false);
    let (mut dv_add, mut dv_rm, mut cf, mut af_set, mut af_rm, mut dxf) = (false, false, false, false, false, false);
    let (mut cols, mut outline) = (false, false);
    for op in ops {
        match &op.kind {
            OpKind::Cell { at, call } => {
                add(&mut e, op.sheet, *at);
                // an op that is not a content write may still seed R3 when styles matter
                let _ = call;
                seeds.push((op.sheet, *at));
            }
            OpKind::WriteCells(cells) => {
                for (at, _) in cells {
                    add(&mut e, op.sheet, *at);
                    seeds.push((op.sheet, *at));
                }
            }
            OpKind::Row { row, call } => {
                assert_eq!(op.sheet, 0, "oracle 4 allows row ops on Sheet1 only");
                e.rows.push(row + 1);
                outline |= matches!(call, crate::journal::op::RowCall::Outline(_));
            }
            OpKind::Cols { call, .. } => {
                assert_eq!(op.sheet, 0, "oracle 4 allows column ops on Sheet1 only");
                cols = true;
                outline |= matches!(call, crate::journal::op::ColCall::Outline(_));
            }
            OpKind::Barrier { range, call } => {
                if !call.workbook_scoped() {
                    assert_eq!(op.sheet, 0, "oracle 4 allows barrier ops on Sheet1 only");
                }
                let parsed = range.as_deref().and_then(|t| crate::CellRange::parse(t).ok());
                match call {
                    B::Merge => merge_add = true,
                    B::MergeClearing => {
                        merge_add = true;
                        if let Some(r) = parsed {
                            for row in r.first.row..=r.last.row {
                                for col in r.first.col..=r.last.col {
                                    let at = CellIndex { row, col };
                                    if at != r.first {
                                        add(&mut e, op.sheet, at);
                                        seeds.push((op.sheet, at));
                                    }
                                }
                            }
                        }
                    }
                    B::Unmerge => merge_rm = true,
                    B::SetHyperlink(_, opts) => {
                        link_add = true;
                        if opts.text.is_some()
                            && let Some(r) = parsed
                        {
                            add(&mut e, op.sheet, r.first);
                            seeds.push((op.sheet, r.first));
                        }
                    }
                    B::RemoveHyperlink => link_rm = true,
                    B::AddValidation(_) => dv_add = true,
                    B::RemoveValidation => dv_rm = true,
                    B::AddConditionalFormat(..) => cf = true,
                    B::SetAutofilter => af_set = true,
                    B::RemoveAutofilter => af_rm = true,
                    B::AddDxf(_) => dxf = true,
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
    // sheet-level rows
    let sheet = |path, kind| Allowed { part: Part::Sheet, path, kind, only: &[] };
    let mut x: Vec<Allowed> = Vec::new();
    if merge_add || merge_rm {
        x.push(sheet("mergeCells", Kind::Container));
        x.extend(add_remove("mergeCells/mergeCell", merge_add, merge_rm));
    }
    if link_add || link_rm {
        x.extend(add_remove("hyperlinks", link_add, link_rm));
        x.extend(add_remove("hyperlinks/hyperlink", link_add, link_rm));
        if link_add {
            x.push(Allowed { part: Part::SheetRels, path: "Relationship", kind: Kind::Create, only: &[] });
        }
    }
    if dv_add || dv_rm {
        if dv_rm {
            x.push(sheet("dataValidations", Kind::Subtree));
        } else {
            x.push(sheet("dataValidations", Kind::Create));
            x.push(sheet("dataValidations", Kind::EditAttrs(&["count"])));
            x.push(sheet("dataValidations/dataValidation", Kind::Create));
        }
    }
    if cf {
        // a new block, a rule appended to a block, or priorities shifted in the others
        x.push(sheet("conditionalFormatting", Kind::Subtree));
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
        x.push(p4::workbook("definedNames/definedName", Kind::Create).only(FILTER_DB));
        x.push(p4::workbook("definedNames/definedName", Kind::EditAttrs(&["hidden"])).only(FILTER_DB));
        x.push(p4::workbook("definedNames/definedName", Kind::Content).only(FILTER_DB));
    }
    if cols {
        x.push(sheet("cols", Kind::Subtree));
    }
    if outline {
        x.push(sheet("sheetFormatPr", Kind::Create));
        x.push(sheet("sheetFormatPr", Kind::EditAttrs(&["outlineLevelRow", "outlineLevelCol"])));
    }
    if dxf || cf {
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
