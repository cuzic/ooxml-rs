//! A skipped or refused string write must not make the next one pay the
//! string registry's activation again: that is a scan of every sheet, so an
//! append cost O(sheet) after a reopen (the second session of the §7.3
//! fixture: 4.6 ms/op at 10,000 rows, 48 ms/op at 100,000). Counts, not time.

use super::fixtures::oracle_workbook;
use super::*;

fn string(a1: &str, v: &str) -> OpInput {
    OpInput { sheet: 0, kind: OpKind::Cell { at: at(a1), call: CellCall::String(v.into()) } }
}

#[test]
fn skipped_string_writes_activate_the_registry_once() {
    let mut j = Journal::open(oracle_workbook("A1:D6")).unwrap();
    assert_eq!(j.shadow().string_activations, 0, "open does not activate");
    for _ in 0..5 {
        // B1 already reads "x": R1 skips it
        j.append(Api::Native, string("B1", "x")).unwrap();
    }
    assert_eq!(j.skipped.len(), 5, "all five were skipped");
    assert_eq!(j.shadow().string_activations, 1, "one scan, not one per skipped write");
    // a write that applies, and one more skip, still no second scan
    j.append(Api::Native, string("B1", "y")).unwrap();
    j.append(Api::Native, string("B1", "y")).unwrap();
    assert_eq!(j.skipped.len(), 6, "the second `y` is skipped too");
    assert_eq!(j.shadow().string_activations, 1);
}

#[test]
fn refused_string_writes_activate_the_registry_once() {
    let mut j = Journal::open(oracle_workbook("A1:D6")).unwrap();
    let before = j.shadow().to_bytes().unwrap();
    for _ in 0..5 {
        // past the string length limit: refused after the plan began
        let long = "a".repeat(40_000);
        assert!(j.append(Api::Native, string("A1", &long)).is_err());
    }
    // refused before any activation, or after exactly one
    assert!(j.shadow().string_activations <= 1);
    j.append(Api::Native, string("B1", "x")).unwrap();
    j.append(Api::Native, string("B1", "x")).unwrap();
    assert!(j.shadow().string_activations <= 1);
    assert_eq!(j.shadow().to_bytes().unwrap(), before, "Err and skip: byte-identical");
}

#[test]
fn dropped_range_writes_activate_the_registry_once() {
    let mut j = Journal::open(oracle_workbook("A1:D6")).unwrap();
    let before = j.shadow().to_bytes().unwrap();
    for _ in 0..5 {
        let w = [(at("B1"), crate::CellWrite::String("x"))];
        assert_eq!(j.write_changed_cells(Api::Native, 0, &w).unwrap(), 0);
    }
    assert_eq!(j.shadow().string_activations, 1);
    assert_eq!(j.shadow().to_bytes().unwrap(), before);
}

/// The parked registry is a scan of the document as it was: any applied op
/// drops it, or a later string write would use stale reference counts.
#[test]
fn an_applied_op_drops_the_parked_registry() {
    let mut j = Journal::open(oracle_workbook("A1:D6")).unwrap();
    j.append(Api::Native, string("B1", "x")).unwrap(); // skipped: parks
    assert_eq!(j.shadow().string_activations, 1);
    // a number over the string cell `B4` changes the count of `t="s"` cells
    let num = OpInput { sheet: 0, kind: OpKind::Cell { at: at("B4"), call: CellCall::Number(1.0) } };
    j.append(Api::Native, num).unwrap();
    j.append(Api::Native, string("A1", "z")).unwrap();
    assert_eq!(j.shadow().string_activations, 2, "scanned again after an applied op");
}
