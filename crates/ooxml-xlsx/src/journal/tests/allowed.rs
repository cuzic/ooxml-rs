//! Oracle 4 (ADR-0024 "Test oracles" 4, §9.1): the byte diff of a Journal's
//! output against its Base lies in the union of the allowed-diff rows.
//!
//! The judge is ADR-0014 §2's byte-exact oracle, `tests/common/p4.rs`,
//! included by path so the integration tests and the Journal tests share one
//! implementation. Only the rows here are Journal-specific.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use ooxml_core::{QName, RawNode, XmlDocument};

use crate::reference::CellIndex;

#[allow(clippy::all, unused_imports, reason = "shared with the integration tests")]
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
    any("sheetData/row", Kind::Container),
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
    /// Cells whose cache a strip may remove: formula cells and the cells of
    /// a `ref` range (array and shared members), as A1 refs on any sheet.
    pub(crate) strip_candidates: Vec<String>,
    /// `c/@s` by (sheet index, A1) for cells that carry one.
    pub(crate) s: HashMap<(usize, String), u32>,
}

fn attr<'n>(n: &'n RawNode, name: &'static str) -> Option<&'n str> {
    n.attr(QName::new("", name))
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
        let doc = XmlDocument::parse(&body).expect("a worksheet");
        let Some(data) = doc.root().elements().find(|e| e.name().local() == "sheetData") else {
            continue;
        };
        for c in data.elements().flat_map(RawNode::elements) {
            let Some(r) = attr(c, "r") else { continue };
            if let Some(s) = attr(c, "s").and_then(|s| s.parse().ok()) {
                out.s.insert((n - 1, r.to_owned()), s);
            }
            for f in c.elements().filter(|e| e.name().local() == "f") {
                out.strip_candidates.push(r.to_owned());
                if let Some((a, b)) = attr(f, "ref").and_then(|r| r.split_once(':'))
                    && let (Some(a), Some(b)) = (CellIndex::parse(a).ok(), CellIndex::parse(b).ok())
                {
                    for row in a.row..=b.row {
                        for col in a.col..=b.col {
                            out.strip_candidates.push(CellIndex { row, col }.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

/// Oracle 4: `Ok` iff the diff of `out` against `base` lies in §9.1's rows,
/// the cells being `changed` (the Journal's changed set, A1 refs) and the
/// Base's formula cells (R3's strip set is a subset of them).
pub(crate) fn locality(base: &[u8], out: &[u8], changed: &[String]) -> Result<(), String> {
    let mut cells = changed.to_vec();
    cells.extend(scan_base(base).strip_candidates);
    p4::check(base, out, "xl/worksheets/sheet1.xml", ROWS, &cells)
}
