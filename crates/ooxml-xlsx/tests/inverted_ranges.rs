//! #926: an inverted `CellRange` (`first` after `last`, built by hand) follows openpyxl: edit APIs
//! refuse it with `InvalidArgument` before any mutation (`Err => byte-identical`); reads are empty.

use ooxml_xlsx::{
    CellIndex, CellRange, CellValue, CellWrite, Error, Journal, ReadOptions, SheetRef, Workbook,
};

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

/// Inverted by 4 rows and 3 columns.
fn inv() -> CellRange {
    CellRange {
        first: at(5, 4),
        last: at(1, 1),
    }
}

fn base() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.write_cells(
        SheetRef::Name("Sheet1"),
        &[
            (at(1, 1), CellWrite::Number(1.0)),
            (at(2, 2), CellWrite::String("x")),
        ],
    )
    .unwrap();
    wb.to_bytes().unwrap()
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, what: &str) {
    assert!(
        matches!(r, Err(Error::InvalidArgument { .. })),
        "{what}: {r:?}"
    );
}

#[test]
fn sequential_apis_refuse_inverted_range() {
    let input = base();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    {
        let mut ws = wb.worksheet_mut("Sheet1").unwrap();
        invalid(ws.unmerge_intersecting(inv()), "unmerge_intersecting");
        invalid(
            ws.reset_merge_follower_styles(inv()),
            "reset_merge_follower_styles",
        );
        invalid(ws.remove_cell_hyperlinks(inv()), "remove_cell_hyperlinks");
        invalid(ws.copy_merge_style(inv(), at(1, 1), &Default::default()), "copy_merge_style");
        invalid(ws.clear_static_array_row(inv()), "clear_static_array_row");
        invalid(
            ws.set_shared_formula(inv(), "A1", vec![]),
            "set_shared_formula",
        );
        invalid(
            ws.set_shared_formula_master(inv(), "A1", CellValue::Empty),
            "set_shared_formula_master",
        );
    }
    invalid(
        wb.worksheet_mut("Sheet1")
            .unwrap()
            .cell_mut(5, 4)
            .unwrap()
            .set_array_formula("1", inv(), false),
        "set_array_formula",
    );
    invalid(
        wb.worksheet_mut("Sheet1")
            .unwrap()
            .move_range(inv(), 1, 1, false),
        "move_range",
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn journal_apis_refuse_inverted_range() {
    let s = SheetRef::Name("Sheet1");
    let input = base();
    // one fresh Journal (no earlier ops) and one with an op already logged
    for earlier in [false, true] {
        let mut j = Journal::from_bytes(input.clone()).unwrap();
        if earlier {
            j.write_cells(s, &[(at(0, 0), CellWrite::Number(2.0))])
                .unwrap();
        }
        let (seq, bytes) = (j.current_seq(), j.to_bytes().unwrap());
        invalid(j.merge(s, inv(), false), "merge");
        invalid(j.merge(s, inv(), true), "merge clearing");
        invalid(j.unmerge(s, inv()), "unmerge");
        invalid(
            j.set_array_formula(s, at(5, 4), inv(), "1"),
            "set_array_formula",
        );
        invalid(j.move_range(s, inv(), 1, 1, false), "move_range");
        assert_eq!(j.current_seq(), seq);
        assert_eq!(j.to_bytes().unwrap(), bytes);
        if !earlier {
            assert_eq!(bytes, input);
        }
    }
}

#[test]
fn reads_and_clear_of_an_inverted_range_are_empty() {
    let input = base();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    assert!(wb.filled_cells(0, &inv()).unwrap().is_empty());
    let read = wb
        .read_range(SheetRef::Name("Sheet1"), inv(), &ReadOptions::default())
        .unwrap();
    assert!(read.cells.is_empty());
    assert_eq!(wb.clear_range(SheetRef::Name("Sheet1"), inv()).unwrap(), 0);
    assert_eq!(wb.to_bytes().unwrap(), input);

    let s = SheetRef::Name("Sheet1");
    for earlier in [false, true] {
        let mut j = Journal::from_bytes(input.clone()).unwrap();
        if earlier {
            j.write_cells(s, &[(at(0, 0), CellWrite::Number(2.0))])
                .unwrap();
        }
        let (seq, bytes) = (j.current_seq(), j.to_bytes().unwrap());
        assert!(j.declared_rich_text(s, inv()).unwrap().is_empty());
        assert!(j.cell_styles(s, inv()).unwrap().is_empty());
        assert!(
            j.read_range(s, inv(), &ReadOptions::default())
                .unwrap()
                .cells
                .is_empty()
        );
        assert_eq!(j.clear_range(s, inv()).unwrap(), 0);
        assert_eq!(j.current_seq(), seq);
        assert_eq!(j.to_bytes().unwrap(), bytes);
    }
}
