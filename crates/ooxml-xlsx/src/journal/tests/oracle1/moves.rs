//! Oracle 1 with a permutation of the existing sheets (ADR-0024 J2e).

use super::*;
use crate::journal::tests::{fixed::rezip_replace, sheets};

fn book() -> Vec<u8> {
    let bytes = rezip_replace(
        &sheets::book(),
        "xl/worksheets/sheet4.xml",
        "<dimension ref=\"A1\"/>",
        "<dimension ref=\"A1:C4\"/>",
    );
    let bytes = rezip_replace(
        &bytes,
        "xl/worksheets/sheet4.xml",
        "</sheetData>",
        r#"<row r="4"><c r="C4"><v>17</v></c></row></sheetData>"#,
    );
    rezip_replace(
        &bytes,
        "xl/workbook.xml",
        "</sheets>",
        r#"</sheets><definedNames><definedName name="LocalValue" localSheetId="2">Sc!$A$1</definedName></definedNames>"#,
    )
}

fn grid(sheet: usize, axis: Axis, insert: bool) -> StructOp {
    StructOp { sheet, axis, insert, at: 1, count: 1 }
}

#[test]
fn sheet_move_only_keeps_keyed_writes_with_their_sheet() {
    let mut pair = Pair::new(&book());
    pair.step(cell(2, "A1", CellCall::Number(29.0))).unwrap();
    pair.step(cell(2, "B2", CellCall::Number(29.0))).unwrap();
    pair.step(sheets::mv(2, 1)).unwrap();
    pair.step(cell(1, "A1", CellCall::Number(2.0))).unwrap();
    pair.step(cell(1, "B2", CellCall::Number(31.0))).unwrap();
    pair.step(cell(2, "B2", CellCall::Number(37.0))).unwrap();
    pair.finish_live();
}

fn move_checked(pair: &mut Pair, from: usize, to: usize) -> Result<(), Error> {
    let before = pair.seq.to_bytes().unwrap();
    let shadow = pair.j.shadow().to_bytes().unwrap();
    let log_len = pair.j.log().len();
    let result = pair.step(sheets::mv(from, to));
    if result.is_err() || from == to {
        assert_eq!(pair.seq.to_bytes().unwrap(), before);
        assert_eq!(pair.j.shadow().to_bytes().unwrap(), shadow);
        assert_eq!(pair.j.log().len(), log_len);
    }
    result
}

#[test]
fn sheet_move_refusals_preserve_bytes_and_same_position_is_noop() {
    let mut pair = Pair::new(&book());
    move_checked(&mut pair, 2, 1).unwrap();
    move_checked(&mut pair, 0, 0).unwrap();
    std::assert_matches!(move_checked(&mut pair, 0, 4), Err(Error::NoSuchSheet(_)));
    std::assert_matches!(move_checked(&mut pair, 3, 1), Err(Error::ReversesThreeDReference(_)));
    pair.finish_live();
}

#[test]
fn inserted_line_keeps_its_id_as_the_sheet_moves() {
    let mut pair = Pair::new(&book());
    pair.step_structural(grid(2, Axis::Row, true)).unwrap();
    move_checked(&mut pair, 2, 0).unwrap();
    pair.step(cell(0, "B2", CellCall::Number(47.0))).unwrap();
    pair.step_structural(grid(0, Axis::Row, false)).unwrap();
    move_checked(&mut pair, 0, 2).unwrap();
    pair.step_structural(grid(2, Axis::Col, true)).unwrap();
    pair.step(cell(2, "B2", CellCall::Number(53.0))).unwrap();
    pair.finish_live();
}

#[test]
fn the_probe_strips_a_restored_formula_on_a_moved_sheet() {
    let mut pair = Pair::new(&book());
    pair.step(cell(0, "A1", CellCall::Number(101.0))).unwrap();
    move_checked(&mut pair, 0, 2).unwrap();
    move_checked(&mut pair, 1, 3).unwrap();
    pair.step(cell(1, "A1", CellCall::Formula("SUM(Sb:Sd!A1)".to_owned()))).unwrap();
    let (strips, refused) = pair.probe();
    assert!(!refused);
    assert!(strips.contains(&(0, at("A1"))), "probe did not follow Sa: {strips:?}");
    pair.finish_live();
}

fn move_cases() -> u32 {
    std::env::var("OOXML_ORACLE1_MOVE_CASES")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(64)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(move_cases()))]

    #[test]
    fn generated_sheet_moves_preserve_oracle1(
        steps in prop::collection::vec((0usize..4, 0usize..5, any::<bool>(), 1i16..1000), 1..10),
        column in any::<bool>(),
        delete in any::<bool>(),
        from in 0usize..4,
        to in 0usize..4,
    ) {
        let mut pair = Pair::new(&book());
        let axis = if column { Axis::Col } else { Axis::Row };
        pair.step(cell(from, "B2", CellCall::Number(17.0))).unwrap();
        if pair.step_structural(grid(from, axis, true)).is_ok() {
            let moved = move_checked(&mut pair, from, to).is_ok();
            let current = if moved { to } else { from };
            pair.step(cell(current, "C3", CellCall::Number(19.0))).unwrap();
            if delete {
                let _ = pair.step_structural(grid(current, axis, false));
            }
            if moved {
                move_checked(&mut pair, to, from).unwrap();
            }
        }
        for (from, to, write, value) in steps {
            let _ = move_checked(&mut pair, from, to);
            if write {
                pair.step(cell(from, "B2", CellCall::Number(f64::from(value)))).unwrap();
            }
        }
        pair.finish_live();
        probe_report();
    }
}
