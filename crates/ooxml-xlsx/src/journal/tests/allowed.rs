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
    /// Every cell an op names, by (sheet, A1), plus the cells of a formula
    /// group a named cell belongs to (a hand-off rewrites the group).
    pub(crate) named: Vec<(usize, String)>,
    /// Some op writes a cell: R3 may strip caches.
    pub(crate) writes_content: bool,
}

/// The cells `ops` name, with the Base's formula groups they touch.
pub(crate) fn expected(base: &BaseScan, ops: &[&OpInput]) -> Expected {
    let mut e = Expected::default();
    let mut add = |sheet: usize, at: CellIndex| {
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
    for op in ops {
        match &op.kind {
            OpKind::Cell { at, .. } => add(op.sheet, *at),
            OpKind::WriteCells(cells) => {
                for (at, _) in cells {
                    add(op.sheet, *at);
                }
            }
            _ => {}
        }
    }
    // content and style writes both seed R3
    e.writes_content = !ops.is_empty();
    e
}

/// Oracle 4: `Ok` iff the diff of `out` against `base` lies in §9.1's rows.
/// Per sheet: the `changed` cells (the Journal's changed set, which must lie
/// in what the ops `expect`) may change and so may their rows; the Base's
/// formula cells may only lose their cached result, and only if some op
/// writes content; `dimension` is the Base's grown to the changed cells;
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
    if expect.writes_content {
        for (sheet, a1) in &scan.strip_candidates {
            cells.push(format!("{}!~{a1}", sheet_part(*sheet)));
        }
    }
    p4::check(base, out, &sheet_part(0), ROWS, &cells)?;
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
