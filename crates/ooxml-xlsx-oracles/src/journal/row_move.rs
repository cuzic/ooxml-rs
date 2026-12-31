//! ADR-0033 R1: after a row op the edited sheet's census slice and row index are moved by the
//! band and updated from the op's plan, not read again (`Narrow::rows`).
//!
//! Every row op of every test compares the moved state with a whole load (`VERIFY_NARROW` and
//! `VERIFY_ROW_SHIFT`, on in tests): a difference panics. Here each fixture also checks that R1
//! was taken or fell back (`ROW_MOVED`), that the output equals the whole rebuild's
//! (`NARROW_OFF`), and that the §7 mutants are seen.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::fixtures::{custom_styles, package, plain};
use crate::mutant_hooks::{Guard, Hook};
use crate::workbook::{NARROW_OFF, ROW_MOVED};
use crate::{CalcPolicy, CellIndex, Error, Workbook};

fn book(sheets: &[(&str, &str)]) -> Vec<u8> {
    let sheets: Vec<(&str, String)> = sheets.iter().map(|(n, rows)| (*n, format!("<sheetData>{rows}</sheetData>"))).collect();
    package(&sheets, &[plain("x")], None, &custom_styles(false))
}

fn rows(n: u32, cell: impl Fn(u32) -> String) -> String {
    (1..=n).map(|r| format!(r#"<row r="{r}">{}</row>"#, cell(r))).collect()
}

fn ins(wb: &mut Workbook, sheet: &str, at: u32, count: u32) {
    wb.worksheet_by_name(sheet).unwrap().insert_rows(at, count).unwrap();
}

fn del(wb: &mut Workbook, sheet: &str, at: u32, count: u32) {
    wb.worksheet_by_name(sheet).unwrap().delete_rows(at, count).unwrap();
}

/// Runs `ops` on `bytes` and returns the workbook and the slices R1 moved; the same ops with
/// every narrowing off write the same bytes.
fn run(bytes: &[u8], ops: impl Fn(&mut Workbook)) -> (Workbook, u32) {
    let before = ROW_MOVED.get();
    let mut wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    ops(&mut wb);
    let moved = ROW_MOVED.get() - before;
    NARROW_OFF.set(true);
    let mut whole = Workbook::from_bytes(bytes.to_vec()).unwrap();
    ops(&mut whole);
    NARROW_OFF.set(false);
    assert!(wb.to_bytes().unwrap() == whole.to_bytes().unwrap(), "R1 changed the output");
    (wb, moved)
}

/// `f` panics (the verification or the `touched` check sees the mutant) with `h` on.
fn killed(h: Hook, f: impl FnOnce()) {
    let r = {
        let _g = Guard::set(h);
        catch_unwind(AssertUnwindSafe(f))
    };
    NARROW_OFF.set(false);
    assert!(r.is_err(), "the mutant {h:?} survived");
}

fn entry(wb: &Workbook, sheet: usize, at: &str) -> crate::census::FCell {
    let at = CellIndex::parse(at).unwrap();
    wb.ts_census().get(wb.ts_census().at(sheet, at).unwrap_or_else(|| panic!("no entry at {at}"))).unwrap().clone()
}

/// `K{r} = A{r}*2` (rewritten at every op) and `L{r} = $A$1` (moved only).
fn own_row() -> Vec<u8> {
    book(&[("Sheet1", &rows(30, |r| format!(r#"<c r="A{r}"><v>{r}</v></c><c r="K{r}"><f>A{r}*2</f><v>{}</v></c><c r="L{r}"><f>$A$1</f><v>1</v></c>"#, r * 2)))])
}

#[test]
fn a_row_op_moves_the_edited_sheet_and_matches_a_whole_rebuild() {
    let b = own_row();
    let (wb, moved) = run(&b, |wb| {
        ins(wb, "Sheet1", 5, 1);
        ins(wb, "Sheet1", 5, 2);
        del(wb, "Sheet1", 3, 4);
        wb.worksheet_by_name("Sheet1").unwrap().cell_mut(20, 0).unwrap().set_number(5.0).unwrap();
        del(wb, "Sheet1", 0, 1);
    });
    assert_eq!(moved, 4, "every row op took R1");
    assert_eq!(entry(&wb, 0, "K20").ts_text(), "A20*2");
    assert!(wb.ts_census().ts_disturbed().is_empty());
    // a later read and write through the moved index
    let mut wb = wb;
    let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
    assert!(ws.cell(20, 0).unwrap().is_some());
    ws.cell_mut(25, 3).unwrap().set_number(1.0).unwrap();
}

#[test]
fn mutants_of_the_moved_census_are_seen() {
    let b = own_row();
    for h in [Hook::RowShiftSkipsOne, Hook::RowCensusTextKept] {
        killed(h, || {
            let mut wb = Workbook::from_bytes(b.clone()).unwrap();
            ins(&mut wb, "Sheet1", 5, 1);
        });
    }
}

/// Rows holding the lowest and the highest column are deleted after the column span was read.
#[test]
fn a_delete_drops_the_column_span() {
    let b = book(&[("Sheet1", r#"<row r="1"><c r="C1"><f>1+1</f><v>2</v></c></row><row r="2"><c r="A2"><v>1</v></c></row><row r="3"><c r="C3"><v>1</v></c></row><row r="4"><c r="Z4"><v>1</v></c></row><row r="5"><c r="D5"><v>1</v></c></row>"#)]);
    let ops = |wb: &mut Workbook| {
        let ws = wb.worksheet_by_name("Sheet1").unwrap();
        assert_eq!(ws.used_range(crate::UsedRange::Stored).unwrap().unwrap().to_string(), "A1:Z5");
        del(wb, "Sheet1", 1, 1);
        del(wb, "Sheet1", 2, 1);
        let ws = wb.worksheet_by_name("Sheet1").unwrap();
        assert_eq!(ws.used_range(crate::UsedRange::Stored).unwrap().unwrap().to_string(), "C1:D3");
    };
    let (_, moved) = run(&b, ops);
    assert_eq!(moved, 2);
    killed(Hook::RowColumnsKept, || {
        ops(&mut Workbook::from_bytes(b.clone()).unwrap());
    });
}

/// §7 strip: `B2 = A1*2` before the band and `Sheet2!A1 = Sheet1!A1` both lose their caches.
#[test]
fn the_strip_lowers_the_moved_entries_and_rescans_a_strip_only_sheet() {
    let b = book(&[
        ("Sheet1", r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="B2"><f>A1*2</f><v>2</v></c></row><row r="12"><c r="B12"><f>A12+1</f><v>1</v></c></row>"#),
        ("Sheet2", r#"<row r="1"><c r="A1"><f>Sheet1!A1</f><v>1</v></c></row>"#),
    ]);
    let (mut wb, moved) = run(&b, |wb| ins(wb, "Sheet1", 9, 1));
    assert_eq!(moved, 1);
    assert!(!entry(&wb, 0, "B2").ts_has_cache());
    assert!(!entry(&wb, 1, "A1").ts_has_cache());
    wb.worksheet_by_name("Sheet1").unwrap().cell_mut(0, 0).unwrap().set_number(3.0).unwrap();
    for h in [Hook::RowStripCacheKept, Hook::RowStripOnlySheetCarried] {
        killed(h, || ins(&mut Workbook::from_bytes(b.clone()).unwrap(), "Sheet1", 9, 1));
    }
}

/// §7 `results_stripped`: a session strip marks an anchor that reads another sheet; the row op
/// does not strip it, and the moved entry reads `false` as a scan gives.
#[test]
fn a_moved_entry_drops_results_stripped() {
    let b = book(&[
        ("Sheet1", r#"<row r="1"><c r="C1"><f t="array" ref="C1:C2">Sheet2!A1:A2</f><v>1</v></c></row><row r="2"><c r="C2"><v>2</v></c></row>"#),
        ("Sheet2", r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row>"#),
    ]);
    let ops = |wb: &mut Workbook| {
        wb.worksheet_by_name("Sheet2").unwrap().cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
        assert!(entry(wb, 0, "C1").ts_results_stripped(), "the fixture marks the anchor");
        ins(wb, "Sheet1", 9, 1);
        assert!(!entry(wb, 0, "C1").ts_results_stripped());
    };
    let (_, moved) = run(&b, ops);
    assert_eq!(moved, 1);
    killed(Hook::RowStrippedFlagKept, || ops(&mut Workbook::from_bytes(b.clone()).unwrap()));
}

/// §7 session formulas: written and cleared before, inside and after the band, on the edited
/// sheet and on another; the moved slice is packed in document order, nothing `disturbed`.
#[test]
fn session_formulas_are_packed_in_document_order() {
    let b = book(&[("Sheet1", &rows(12, |r| format!(r#"<c r="A{r}"><v>{r}</v></c><c r="B{r}"><f>A{r}+1</f><v>1</v></c>"#))), ("Sheet2", r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row>"#)]);
    let ops = |wb: &mut Workbook| {
        for sheet in ["Sheet1", "Sheet2"] {
            let mut ws = wb.worksheet_by_name(sheet).unwrap();
            ws.cell_mut(10, 3).unwrap().set_formula("A1*3").unwrap();
            ws.cell_mut(4, 3).unwrap().set_formula("A2*3").unwrap();
            ws.cell_mut(0, 3).unwrap().set_formula("A3*3").unwrap();
        }
        wb.worksheet_by_name("Sheet1").unwrap().cell_mut(6, 1).unwrap().clear_value().unwrap();
        assert!(wb.ts_census().ts_disturbed().contains(&0));
        ins(wb, "Sheet1", 4, 2);
        assert!(wb.ts_census().ts_disturbed().is_empty());
    };
    let (_, moved) = run(&b, ops);
    assert_eq!(moved, 1);
    killed(Hook::RowDisturbedOrderKept, || ops(&mut Workbook::from_bytes(b.clone()).unwrap()));
}

/// §7 out of order: duplicate and descending rows and a row whose cells descend take the whole
/// rebuild, with `Ok` and main's bytes.
#[test]
fn out_of_order_rows_and_cells_fall_back() {
    for sheet in [
        r#"<row r="5"><c r="A5"><f>1+1</f><v>2</v></c></row><row r="5"><c r="B5"><v>1</v></c></row><row r="8"><c r="A8"><v>1</v></c></row>"#,
        r#"<row r="8"><c r="A8"><f>1+1</f><v>2</v></c></row><row r="5"><c r="B5"><v>1</v></c></row>"#,
        // two formulas in reverse: a move by position would reorder the fids, so the verification
        // panics if this row is not caught (round 1 m2)
        r#"<row r="5"><c r="C5"><f>1+1</f><v>2</v></c><c r="B5"><f>2+2</f><v>4</v></c></row><row r="8"><c r="A8"><v>1</v></c></row>"#,
    ] {
        let (_, moved) = run(&book(&[("Sheet1", sheet)]), |wb| {
            ins(wb, "Sheet1", 1, 1);
            del(wb, "Sheet1", 0, 1);
        });
        assert_eq!(moved, 0, "{sheet}");
    }
}

/// §7 indented delete: whitespace between the rows; two and three consecutive rows deleted,
/// then a read and a write after the band through the moved index.
#[test]
fn an_indented_delete_lowers_the_items_by_the_removed_range() {
    let sheet: String = (1..=12).map(|r| format!("\n    <row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c><c r=\"B{r}\"><f>A{r}+1</f><v>1</v></c></row>")).collect::<String>() + "\n  ";
    let b = book(&[("Sheet1", &sheet)]);
    let ops = |wb: &mut Workbook| {
        del(wb, "Sheet1", 2, 2);
        del(wb, "Sheet1", 4, 3);
        let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
        assert_eq!(ws.cell(6, 0).unwrap().unwrap().value().unwrap(), crate::CellValue::Number(12.0));
        ws.cell_mut(6, 2).unwrap().set_number(4.0).unwrap();
        ws.cell_mut(5, 4).unwrap().set_number(4.0).unwrap();
    };
    let (_, moved) = run(&b, ops);
    assert_eq!(moved, 2);
    for h in [Hook::RowWhitespaceNotCounted, Hook::RowIndexItemsKept] {
        killed(h, || ops(&mut Workbook::from_bytes(b.clone()).unwrap()));
    }
}

/// §7: a row without `r` (implicit references) is refused before R1 (`Err` ⇒ byte-identical);
/// a `bx` formula (the narrowing filter) takes the whole rebuild.
#[test]
fn implicit_references_and_the_narrowing_filter() {
    let b = book(&[("Sheet1", r#"<row><c><f>1+1</f><v>2</v></c></row><row r="3"><c r="A3"><v>1</v></c></row>"#)]);
    let mut wb = Workbook::from_bytes(b.clone()).unwrap();
    assert!(wb.worksheet_by_name("Sheet1").unwrap().insert_rows(1, 1).is_err());
    assert!(wb.to_bytes().unwrap() == Workbook::from_bytes(b).unwrap().to_bytes().unwrap(), "Err => byte-identical");
    let b = book(&[("Sheet1", r#"<row r="1"><c r="A1"><f bx="1">1+1</f><v>2</v></c></row><row r="3"><c r="A3"><f>A1</f><v>2</v></c></row>"#)]);
    let (wb, moved) = run(&b, |wb| ins(wb, "Sheet1", 1, 1));
    assert!(wb.ts_census().ts_bx_any());
    assert_eq!(moved, 0);
}

/// §7 ambiguous group (round 5 m1): any row op is refused and nothing changes, whether the
/// group is on the edited sheet or another.
#[test]
fn an_ambiguous_group_refuses_the_row_op() {
    let group = r#"<row r="1"><c r="A1"><f t="shared" ref="A1:A2" si="0">B1</f><v>1</v></c></row><row r="2"><c r="A2"><f t="shared" si="0"/><v>2</v></c></row><row r="5"><c r="A5"><f t="shared" ref="A5:A6" si="0">C5</f><v>5</v></c></row><row r="6"><c r="A6"><f t="shared" si="0"/><v>6</v></c></row>"#;
    for b in [book(&[("Sheet1", group)]), book(&[("Sheet1", r#"<row r="1"><c r="A1"><v>1</v></c></row>"#), ("Sheet2", group)])] {
        let mut wb = Workbook::from_bytes(b.clone()).unwrap();
        let before = wb.to_bytes().unwrap();
        let r = wb.worksheet_by_name("Sheet1").unwrap().insert_rows(10, 1);
        assert!(matches!(r, Err(Error::UnrewritableReference { .. })), "{r:?}");
        assert!(wb.to_bytes().unwrap() == before, "Err => byte-identical");
    }
}

/// §7 two `f` in one cell (round 5 m3): the whole rebuild.
#[test]
fn a_cell_with_two_formulas_falls_back() {
    let b = book(&[("Sheet1", r#"<row r="10"><c r="A10"><v>1</v></c><c r="B10"><f>A10*2</f><f>A10*3</f></c></row>"#)]);
    let (wb, moved) = run(&b, |wb| ins(wb, "Sheet1", 4, 1));
    assert_eq!(moved, 0);
    assert_eq!(entry(&wb, 0, "B11").ts_text(), "A10*3", "the scan keeps the last f");
    killed(Hook::RowDoubleFMoved, || ins(&mut Workbook::from_bytes(b.clone()).unwrap(), "Sheet1", 4, 1));
}

/// §7 wrapped grid (round 4 m1): a delete of the wrapping row takes the whole rebuild, the index
/// reads `wrapped_grid` false and a later write succeeds.
#[test]
fn a_wrapped_grid_falls_back() {
    let b = book(&[("Sheet1", r#"<row r="2"><c r="A2"><f>1+1</f><v>2</v></c></row><row r="7"><x:wrap xmlns:x="urn:x"><c r="A7"/></x:wrap></row><row r="9"><c r="A9"><v>1</v></c></row>"#)]);
    let ops = |wb: &mut Workbook| {
        del(wb, "Sheet1", 6, 1);
        wb.worksheet_by_name("Sheet1").unwrap().cell_mut(3, 3).unwrap().set_number(1.0).unwrap();
    };
    let (wb, moved) = run(&b, ops);
    assert_eq!(moved, 0);
    assert!(!wb.ts_indexes()[&0].wrapped_grid());
    killed(Hook::RowWrappedGridMoved, || ops(&mut Workbook::from_bytes(b.clone()).unwrap()));
}

/// §7 plan edits (round 4 m2): a shared group whose anchor is deleted (the promoted member reads
/// `master: true`), a group detached by the op, a data table whose `r1` moves, a formula cell in
/// an array's result range the strip clears though it is no dependent, and deleted `vm` cells.
#[test]
fn the_plan_edits_update_the_moved_entries() {
    let b = book(&[("Sheet1", concat!(
        r#"<row r="1"><c r="A1"><v>1</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" ref="B2:B4" si="0">A2*2</f><v>4</v></c><c r="C2"><f t="shared" ref="C2:C3" si="1">A2*3</f><v>6</v></c></row>"#,
        r#"<row r="3"><c r="A3" vm="1"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>6</v></c><c r="C3"><f t="shared" si="1"/><v>9</v></c><c r="D3" vm="1"><f>1+1</f><v>2</v></c></row>"#,
        r#"<row r="4"><c r="B4"><f t="shared" si="0"/><v>8</v></c></row>"#,
        r#"<row r="6"><c r="E6"><f t="array" ref="E6:E8">A1:A3*2</f><v>2</v></c></row><row r="7"><c r="E7"><f>1+1</f><v>2</v></c></row><row r="8"><c r="E8"><v>6</v></c></row>"#,
        r#"<row r="20"><c r="A20"><v>1</v></c></row>"#,
        r#"<row r="22"><c r="B22"><f t="dataTable" ref="B22:B23" dt2D="0" dtr="0" r1="A20"/><v>1</v></c></row><row r="23"><c r="B23"><v>2</v></c></row>"#,
    ))]);
    // the insert: the data table's r1 moves, E7 (in E6's result range) loses its cache
    let (wb, moved) = run(&b, |wb| ins(wb, "Sheet1", 9, 1));
    assert_eq!(moved, 1);
    assert!(!entry(&wb, 0, "E7").ts_has_cache(), "stripped by position");
    assert_eq!(entry(&wb, 0, "B23").ts_range().unwrap().to_string(), "B23:B24");
    killed(Hook::RowStripByFid, || ins(&mut Workbook::from_bytes(b.clone()).unwrap(), "Sheet1", 9, 1));
    // the delete of row 2: B3 becomes the master of si 0, C3 is detached; row 3's `vm` cells go
    let (wb, moved) = run(&b, |wb| del(wb, "Sheet1", 1, 1));
    assert_eq!(moved, 1);
    assert_eq!(entry(&wb, 0, "B2").ts_kind(), crate::census::FKind::Shared { si: 0, master: true });
    assert_eq!(entry(&wb, 0, "C2").ts_kind(), crate::census::FKind::Normal);
    let (wb, _) = run(&b, |wb| del(wb, "Sheet1", 2, 1));
    assert!(wb.ts_census().ts_vm_cells().is_empty());
    killed(Hook::RowKindNotDerived, || del(&mut Workbook::from_bytes(b.clone()).unwrap(), "Sheet1", 1, 1));
    killed(Hook::RowVmCellsKept, || del(&mut Workbook::from_bytes(b.clone()).unwrap(), "Sheet1", 2, 1));
}

/// The Journal's shadow (`Deferred`, no strip) takes R1 too.
#[test]
fn the_shadow_takes_r1_under_deferred() {
    let b = own_row();
    let mut wb = Workbook::from_bytes(b).unwrap();
    wb.set_calc_policy(CalcPolicy::Deferred);
    let before = ROW_MOVED.get();
    ins(&mut wb, "Sheet1", 5, 1);
    del(&mut wb, "Sheet1", 5, 1);
    assert_eq!(ROW_MOVED.get() - before, 2);
}
