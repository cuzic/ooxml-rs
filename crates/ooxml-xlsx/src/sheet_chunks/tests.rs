//! ADR-0030 D1 (8): the exact cuts and keys of the §2 rule.

use super::*;
use crate::mutant_hooks::{Guard, Hook};

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1"/><sheetData>"#;

fn sheet(rows: impl IntoIterator<Item = u32>) -> String {
    let mut s = String::from(HEAD);
    for n in rows {
        s.push_str(&format!(r#"<row r="{n}"><c r="A{n}"><v>{n}</v></c></row>"#));
    }
    s + "</sheetData></worksheet>"
}

/// The header chunk, then a chunk at each `(row, group)`.
fn cuts(text: &str, rows: &[(u32, u32)]) -> Vec<(usize, ChunkKey)> {
    let mut v = vec![(0, ChunkKey::Header)];
    v.extend(rows.iter().map(|&(n, g)| (text.find(&format!(r#"<row r="{n}">"#)).unwrap(), ChunkKey::Group(g))));
    v
}

#[test]
fn a_sheet_of_even_rows_splits_on_each_row_group() {
    let text = sheet((1..=2000).map(|i| 2 * i));
    assert_eq!(boundaries(text.as_bytes()), cuts(&text, &[(2, 0), (1026, 1), (2050, 2), (3074, 3)]));
}

#[test]
fn a_sheet_from_row_1500_splits_on_each_row_group() {
    let text = sheet(1500..=5000);
    assert_eq!(boundaries(text.as_bytes()), cuts(&text, &[(1500, 1), (2049, 2), (3073, 3), (4097, 4)]));
}

/// Round 2 n1: overflow, `0`, leading zeros, a prefix, rows without `r`,
/// numbers that go down or repeat.
#[test]
fn the_scan_counts_only_row_numbers_of_a_u32_above_zero() {
    let text = format!(
        r#"{HEAD}<row r="0"/><row r="4294967296"/><row r="0001"/><row spans="1:1"/><x:row r="2000"/><row r="1025x"/><row r="1026"/><row r="5"/><row r="5"/><row r="4294967295"/></sheetData></worksheet>"#
    );
    let at = |s: &str| text.find(s).unwrap();
    assert_eq!(
        boundaries(text.as_bytes()),
        vec![
            (0, ChunkKey::Header),
            (at(r#"<row r="0001""#), ChunkKey::Group(0)),
            (at(r#"<row r="1026""#), ChunkKey::Group(1)),
            (at(r#"<row r="5""#), ChunkKey::Group(0)),
            (at(r#"<row r="4294967295""#), ChunkKey::Group(4_194_303)),
        ]
    );
    // a sheet whose rows all have a prefix has no row chunk
    let prefixed = sheet(1..=3000).replace("<row ", "<x:row ");
    assert_eq!(boundaries(prefixed.as_bytes()), vec![(0, ChunkKey::Header)]);
}

#[test]
fn sheet_chunk_mutants_are_killed() {
    let cases: [(Hook, &str, fn()); 2] = [
        (Hook::ChunkModRows, "a_sheet_of_even_rows_splits_on_each_row_group", a_sheet_of_even_rows_splits_on_each_row_group),
        (Hook::ChunkHeaderInFirstRows, "a_sheet_from_row_1500_splits_on_each_row_group", a_sheet_from_row_1500_splits_on_each_row_group),
    ];
    for (hook, killer, f) in cases {
        let _on = Guard::set(hook);
        assert!(std::panic::catch_unwind(f).is_err(), "{hook:?} survives {killer}");
    }
}
