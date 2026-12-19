//! The public Journal API from outside the crate (ADR-0023 U8a).

use ooxml_xlsx::{
    CellIndex, CellRange, CellValue, CellWrite, Error, Journal, ReadOptions, SheetRef, TruncateRefusal, UsedRange,
    Workbook,
};

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

fn range(r0: u32, c0: u32, r1: u32, c1: u32) -> CellRange {
    CellRange { first: at(r0, c0), last: at(r1, c1) }
}

fn sheet1<'a>() -> SheetRef<'a> {
    SheetRef::Name("Sheet1")
}

/// A base with a number, a string, a formula and a date.
fn base() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.write_cells(
        sheet1(),
        &[
            (at(0, 0), CellWrite::Number(1.0)),
            (at(0, 1), CellWrite::String("x")),
            (at(1, 0), CellWrite::Formula("A1*2")),
            (at(2, 0), CellWrite::IsoDate("2024-03-05T00:00:00.000Z")),
        ],
    )
    .unwrap();
    wb.to_bytes().unwrap()
}

fn read(wb: &mut Workbook, sheet: SheetRef<'_>) -> ooxml_xlsx::RangeRead {
    let o = ReadOptions { formulas: ooxml_xlsx::FormulaRead::Text, ..ReadOptions::default() };
    wb.read_range(sheet, range(0, 0, 9, 4), &o).unwrap()
}

fn read_j(j: &mut Journal, sheet: SheetRef<'_>) -> ooxml_xlsx::RangeRead {
    let o = ReadOptions { formulas: ooxml_xlsx::FormulaRead::Text, ..ReadOptions::default() };
    j.read_range(sheet, range(0, 0, 9, 4), &o).unwrap()
}

#[test]
fn open_read_write_save_reopen_uses_every_public_method() {
    let dir = std::env::temp_dir().join(format!("ooxml-u8a-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("in.xlsx");
    std::fs::write(&src, base()).unwrap();

    let mut j = Journal::open(&src).unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);
    assert!(!j.date1904().unwrap());
    assert!(j.edit_refusal().is_none());
    assert!(j.defined_names().unwrap().is_empty());
    assert!(matches!(j.resolve_defined_name("nope", None), Err(Error::NoSuchName(_))));
    let used = j.used_range(sheet1(), UsedRange::Values).unwrap().unwrap();
    assert_eq!(used.last, at(2, 1));
    assert_eq!(j.first_free_row(sheet1(), None, UsedRange::Values).unwrap(), Some(3));
    let r = read_j(&mut j, sheet1());
    assert_eq!(r.cells[0].value, ooxml_xlsx::ReadValue::Number(1.0));

    let s0 = j.current_seq();
    j.write_cells(sheet1(), &[(at(4, 0), CellWrite::Number(5.0))]).unwrap();
    assert!(j.current_seq() > s0);
    assert_eq!(j.write_changed_cells(sheet1(), &[(at(4, 0), CellWrite::Number(5.0))]).unwrap(), 0);
    assert_eq!(j.write_changed_cells(sheet1(), &[(at(4, 1), CellWrite::String("y"))]).unwrap(), 1);
    assert_eq!(j.clear_range(sheet1(), range(4, 1, 4, 1)).unwrap(), 1);
    j.add_sheet("Two", 1).unwrap();
    j.rename_sheet("Two", "Three").unwrap();
    j.move_sheet(1, 0).unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Three", "Sheet1"]);
    j.insert_rows(sheet1(), 0, 1).unwrap();
    j.insert_cols(sheet1(), 0, 1).unwrap();
    j.delete_cols(sheet1(), 0, 1).unwrap();
    j.delete_rows(sheet1(), 0, 1).unwrap();
    j.delete_sheet("Three").unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);

    let out = dir.join("out.xlsx");
    j.save(&out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), j.to_bytes().unwrap(), "save writes the commit bytes");
    let mut back = Journal::open(&out).unwrap();
    let r = read_j(&mut back, sheet1());
    assert_eq!(r.cells[4 * 5].value, ooxml_xlsx::ReadValue::Number(5.0));
    let mut wb = Workbook::open(&out).unwrap();
    assert_eq!(read(&mut wb, sheet1()), r);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_journal_starts_from_the_template() {
    let mut j = Journal::new().unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);
    assert_eq!(j.current_seq(), 0);
    j.write_cells(sheet1(), &[(at(0, 0), CellWrite::String("hi"))]).unwrap();
    let bytes = j.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(bytes).unwrap();
    assert_eq!(read(&mut wb, sheet1()).cells[0].value, ooxml_xlsx::ReadValue::Text("hi".into()));
}

#[test]
fn refusals_change_nothing_and_have_their_kind() {
    let bytes = base(); // one Base for both Journals (the clock stamp, see below)
    let mut j = Journal::from_bytes(bytes.clone()).unwrap();
    j.write_cells(sheet1(), &[(at(5, 0), CellWrite::Number(9.0))]).unwrap();
    let seq = j.current_seq();
    let cached = CellValue::Number(1.0);
    let bad_number = [(at(6, 0), CellWrite::Number(f64::NAN))];
    let fwr = [(at(6, 0), CellWrite::FormulaWithResult("1+1", &cached))];
    let bad_formula = [(at(6, 0), CellWrite::Formula("1+"))];
    let ok_then_bad = [(at(7, 0), CellWrite::Number(1.0)), (at(6, 0), CellWrite::Formula("1+"))];

    let mut kinds = Vec::new();
    let mut check = |j: &mut Journal, e: Error| {
        assert_eq!(j.current_seq(), seq, "{e}");
        kinds.push(e.kind());
    };
    let e = j.write_cells(sheet1(), &bad_number).unwrap_err();
    check(&mut j, e);
    let e = j.write_cells(sheet1(), &fwr).unwrap_err();
    check(&mut j, e);
    let e = j.write_cells(sheet1(), &bad_formula).unwrap_err();
    check(&mut j, e);
    let e = j.write_cells(sheet1(), &ok_then_bad).unwrap_err();
    check(&mut j, e);
    let e = j.write_cells(SheetRef::Name("Nope"), &bad_number).unwrap_err();
    check(&mut j, e);
    let e = j.write_cells(SheetRef::Index(7), &bad_number).unwrap_err();
    check(&mut j, e);
    let e = j.insert_rows(sheet1(), 0, 0).unwrap_err();
    check(&mut j, e);
    let e = j.rename_sheet("Nope", "X").unwrap_err();
    check(&mut j, e);
    let e = j.truncate(seq + 1).unwrap_err();
    check(&mut j, e);
    assert_eq!(
        kinds,
        [
            "InvalidNumber",
            "JournalUnsupported",
            "InvalidFormula",
            "InvalidFormula",
            "NoSuchSheet",
            "NoSuchSheet",
            "InvalidStructuralBand",
            "NoSuchSheet",
            "TruncateRefused"
        ]
    );
    // the bytes are those of a Journal that never saw the refused calls
    let mut clean = Journal::from_bytes(bytes).unwrap();
    clean.write_cells(sheet1(), &[(at(5, 0), CellWrite::Number(9.0))]).unwrap();
    assert_eq!(j.to_bytes().unwrap(), clean.to_bytes().unwrap());
}

#[test]
fn truncate_refusals_carry_their_reason() {
    let mut j = Journal::from_bytes(base()).unwrap();
    let entry = j.current_seq();
    j.write_cells(sheet1(), &[(at(5, 0), CellWrite::Number(9.0))]).unwrap();
    let last = j.current_seq();
    let Err(Error::TruncateRefused { seq, reason }) = j.truncate(last + 3) else { panic!("past end") };
    assert_eq!((seq, reason), (last + 3, TruncateRefusal::PastEnd { last }));
    assert_eq!(j.current_seq(), last);
    j.to_bytes().unwrap();
    let committed = j.current_seq();
    let before = j.to_bytes().unwrap();
    let Err(e) = j.truncate(entry) else { panic!("before commit") };
    assert_eq!(e.kind(), "TruncateRefused");
    assert!(matches!(e, Error::TruncateRefused { reason: TruncateRefusal::BeforeCommit { .. }, .. }));
    assert_eq!(j.current_seq(), committed);
    assert_eq!(j.to_bytes().unwrap(), before);
}

#[test]
fn transaction_round_trip_restores_the_entry_state() {
    // one Base for both: `Workbook::new` stamps created/modified with the
    // wall clock to the second, so two `base()` calls straddling a second
    // differ in docProps/core.xml (a flaky failure on CI, PR #535)
    let bytes = base();
    for prefix in [false, true] {
        let mut j = Journal::from_bytes(bytes.clone()).unwrap();
        let mut reference = Journal::from_bytes(bytes.clone()).unwrap();
        if prefix {
            for x in [&mut j, &mut reference] {
                x.write_cells(sheet1(), &[(at(3, 3), CellWrite::String("kept"))]).unwrap();
            }
        }
        let e = j.current_seq();
        j.write_cells(sheet1(), &[(at(0, 0), CellWrite::Number(100.0)), (at(8, 0), CellWrite::Formula("A1+1"))]).unwrap();
        j.insert_rows(sheet1(), 1, 2).unwrap();
        j.add_sheet("Tmp", 1).unwrap();
        j.rename_sheet("Sheet1", "Renamed").unwrap();
        j.delete_cols(SheetRef::Name("Renamed"), 0, 1).unwrap();
        j.clear_range(SheetRef::Name("Renamed"), range(0, 0, 9, 4)).unwrap();
        assert!(j.current_seq() > e);
        j.truncate(e).unwrap();
        assert_eq!(j.current_seq(), e);
        assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);
        assert_eq!(j.to_bytes().unwrap(), reference.to_bytes().unwrap(), "prefix {prefix}");
    }
}

#[test]
fn commit_then_truncate_to_the_entry_is_refused_and_changes_nothing() {
    let mut j = Journal::from_bytes(base()).unwrap();
    let e = j.current_seq();
    j.write_cells(sheet1(), &[(at(0, 0), CellWrite::Number(7.0))]).unwrap();
    let committed = j.to_bytes().unwrap();
    let seq = j.current_seq();
    assert!(seq > e);
    let err = j.truncate(e).unwrap_err();
    assert_eq!(err.kind(), "TruncateRefused");
    assert_eq!(j.current_seq(), seq);
    assert_eq!(j.to_bytes().unwrap(), committed);
}

/// The same calls on the sequential `Workbook` and on the Journal read, and
/// save to something that reads, the same.
#[test]
fn matches_the_sequential_workbook() {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    let mut j = Journal::from_bytes(base()).unwrap();

    let cached = [
        (at(3, 0), CellWrite::Number(2.5)),
        (at(3, 1), CellWrite::Bool(true)),
        (at(3, 2), CellWrite::IsoDate("2020-02-29T00:00:00.000Z")),
        (at(3, 3), CellWrite::Formula("SUM(A1:A4)")),
        (at(0, 1), CellWrite::Clear),
    ];
    wb.write_cells(sheet1(), &cached).unwrap();
    j.write_cells(sheet1(), &cached).unwrap();
    wb.add_sheet("Other", 1).unwrap();
    j.add_sheet("Other", 1).unwrap();
    wb.write_cells(SheetRef::Name("Other"), &[(at(0, 0), CellWrite::String("o"))]).unwrap();
    j.write_cells(SheetRef::Name("Other"), &[(at(0, 0), CellWrite::String("o"))]).unwrap();
    wb.worksheet_by_name("Sheet1").unwrap().insert_rows(1, 2).unwrap();
    j.insert_rows(sheet1(), 1, 2).unwrap();
    wb.worksheet_by_name("Sheet1").unwrap().delete_cols(1, 1).unwrap();
    j.delete_cols(sheet1(), 1, 1).unwrap();
    wb.rename_sheet("Other", "Renamed").unwrap();
    j.rename_sheet("Other", "Renamed").unwrap();
    wb.move_sheet(1, 0).unwrap();
    j.move_sheet(1, 0).unwrap();

    assert_eq!(j.sheet_names().unwrap(), wb.sheet_names().collect::<Vec<_>>());
    for name in ["Sheet1", "Renamed"] {
        let s = SheetRef::Name(name);
        assert_eq!(read_j(&mut j, s), read(&mut wb, s), "{name}");
        for mode in [UsedRange::Values, UsedRange::Stored] {
            assert_eq!(j.used_range(s, mode).unwrap(), wb.used_range(s, mode).unwrap(), "{name}");
            assert_eq!(
                j.first_free_row(s, None, mode).unwrap(),
                wb.first_free_row(s, None, mode).unwrap(),
                "{name}"
            );
        }
    }
    let mut saved_wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let mut saved_j = Workbook::from_bytes(j.to_bytes().unwrap()).unwrap();
    assert_eq!(saved_j.sheet_names().collect::<Vec<_>>(), saved_wb.sheet_names().collect::<Vec<_>>());
    for name in ["Sheet1", "Renamed"] {
        let s = SheetRef::Name(name);
        assert_eq!(read(&mut saved_j, s), read(&mut saved_wb, s), "saved {name}");
        assert_eq!(
            saved_j.used_range(s, UsedRange::Stored).unwrap(),
            saved_wb.used_range(s, UsedRange::Stored).unwrap()
        );
    }
}

#[test]
fn journal_is_send() {
    fn is_send<T: Send>(_: &T) {}
    is_send(&Journal::new().unwrap());
}

/// Round 1 M1: `save(path)` writes the commit's bytes (`to_bytes()`), not a
/// re-zipped copy: an unedited save of a third-party file is the file itself.
#[test]
fn save_writes_the_bytes_of_to_bytes_for_reference_fixtures() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/xlsx");
    let dir = std::env::temp_dir().join(format!("ooxml-u8a-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = Vec::new();
    for sub in ["poi", "calamine", "poi-phase2"] {
        if let Ok(rd) = std::fs::read_dir(root.join(sub)) {
            files.extend(rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "xlsx")));
        }
    }
    files.sort();
    let (mut unedited, mut edited, mut rewritten_before) = (0, 0, 0);
    for f in files {
        let input = std::fs::read(&f).unwrap();
        let Ok(mut j) = Journal::from_bytes(input.clone()) else { continue };
        let out = dir.join("unedited.xlsx");
        j.save(&out).unwrap();
        let saved = std::fs::read(&out).unwrap();
        assert_eq!(saved, j.to_bytes().unwrap(), "{}", f.display());
        assert_eq!(saved, input, "{}: an unedited save is the input", f.display());
        unedited += 1;
        // the bytes the old re-serializing writer produced differ for some files
        if ooxml_core::Package::from_bytes(input.clone()).unwrap().to_bytes().unwrap() != input {
            rewritten_before += 1;
        }

        let mut j = Journal::from_bytes(input).unwrap();
        if j.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(7.0))]).is_err() {
            continue;
        }
        let out = dir.join("edited.xlsx");
        j.save(&out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), j.to_bytes().unwrap(), "{}", f.display());
        edited += 1;
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(unedited >= 5 && edited >= 5, "{unedited} {edited}");
    assert!(rewritten_before >= 1, "the corpus has a file the old writer rewrote");
}

// ---- ADR-0031 P: names, print references, tab colour, table renames, copy_sheet ----

/// `base()` with the table `Sales` on `Sheet1!E1:F3` (headers `h1`, `h2`), a
/// formula reading it, and a second sheet `Two`.
fn p_base() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    wb.write_cells(
        sheet1(),
        &[
            (at(0, 4), CellWrite::String("h1")),
            (at(0, 5), CellWrite::String("h2")),
            (at(1, 4), CellWrite::Number(3.0)),
            (at(2, 4), CellWrite::Number(4.0)),
            (at(4, 0), CellWrite::Formula("SUM(Sales[h1])")),
        ],
    )
    .unwrap();
    wb.worksheet_by_name("Sheet1")
        .unwrap()
        .add_table(ooxml_xlsx::Table::new(CellRange::parse("E1:F3").unwrap()).name("Sales"))
        .unwrap();
    wb.add_sheet("Two", 1).unwrap();
    wb.to_bytes().unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

/// The `<tabColor …/>` of a sheet part, if any.
fn tab_color(xml: &str) -> Option<String> {
    let start = xml.find("<tabColor")?;
    Some(xml[start..start + xml[start..].find("/>").unwrap() + 2].to_owned())
}

/// What the two outputs must agree on: names, sheets, cells, tab colours, table XML.
fn same_as_sequential(wb: &mut Workbook, j: &mut Journal) {
    let (seq, jour) = (wb.to_bytes().unwrap(), j.to_bytes().unwrap());
    // The content checks below stay as diagnostics; bytes are the contract.
    let bytes_equal = seq == jour;
    let (mut seq_wb, mut jour_wb) = (Workbook::from_bytes(seq.clone()).unwrap(), Workbook::from_bytes(jour.clone()).unwrap());
    let names: Vec<String> = seq_wb.sheet_names().map(str::to_owned).collect();
    assert_eq!(jour_wb.sheet_names().collect::<Vec<_>>(), names);
    assert_eq!(jour_wb.defined_names().unwrap(), seq_wb.defined_names().unwrap());
    for name in &names {
        let s = SheetRef::Name(name);
        assert_eq!(read(&mut jour_wb, s), read(&mut seq_wb, s), "{name}");
        let (sp, jp) = (
            seq_wb.worksheet_by_name(name).unwrap().part_name().to_owned(),
            jour_wb.worksheet_by_name(name).unwrap().part_name().to_owned(),
        );
        assert_eq!(tab_color(&part(&jour, &jp)), tab_color(&part(&seq, &sp)), "{name}");
    }
    assert_eq!(part(&jour, "xl/tables/table1.xml"), part(&seq, "xl/tables/table1.xml"));
    assert!(bytes_equal, "Journal::to_bytes differs from Workbook::to_bytes");
}

#[test]
fn p_ops_match_the_sequential_workbook() {
    let bytes = p_base();
    let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
    let mut j = Journal::from_bytes(bytes).unwrap();

    wb.set_global_defined_name("Total", "Sheet1!$A$1").unwrap();
    j.set_global_defined_name("Total", "Sheet1!$A$1").unwrap();
    wb.set_defined_name("Local", "Two!$B$2", Some(1), Some("on Two")).unwrap();
    j.set_defined_name("Local", "Two!$B$2", Some(1), Some("on Two")).unwrap();
    wb.set_global_defined_names([("A1st", "Sheet1!$A$2"), ("Total", "")]).unwrap();
    j.set_global_defined_names([("A1st", "Sheet1!$A$2"), ("Total", "")]).unwrap();
    wb.set_defined_names([("B2nd", "Sheet1!$B$1", None, None), ("Scoped", "Sheet1!$C$1", Some(0), None)]).unwrap();
    j.set_defined_names([("B2nd", "Sheet1!$B$1", None, None), ("Scoped", "Sheet1!$C$1", Some(0), None)]).unwrap();
    let area = ["Sheet1!$A$1:$C$9".to_owned()];
    wb.worksheet_by_name("Sheet1").unwrap().set_print_references(false, &area).unwrap();
    j.set_print_references(sheet1(), false, &area).unwrap();
    let titles = ["Two!$1:$1".to_owned()];
    wb.worksheet_by_name("Two").unwrap().set_print_references(true, &titles).unwrap();
    j.set_print_references(SheetRef::Index(1), true, &titles).unwrap();
    wb.set_tab_color("Sheet1", Some(0x00FF00)).unwrap();
    j.set_tab_color("Sheet1", Some(0x00FF00)).unwrap();
    let theme = [("theme", "4".to_owned()), ("tint", "0.5".to_owned())];
    wb.set_tab_color_attributes("Two", &theme).unwrap();
    j.set_tab_color_attributes("Two", &theme).unwrap();
    wb.rename_table("Sales", "Revenue").unwrap();
    j.rename_table("Sales", "Revenue").unwrap();
    wb.rename_table_column("Revenue", "h1", "Qty").unwrap();
    j.rename_table_column("Revenue", "h1", "Qty").unwrap();
    wb.write_cells(sheet1(), &[(at(1, 4), CellWrite::Number(30.0))]).unwrap();
    j.write_cells(sheet1(), &[(at(1, 4), CellWrite::Number(30.0))]).unwrap();
    wb.copy_sheet(SheetRef::Name("Two"), "Two copy", 2).unwrap();
    j.copy_sheet(SheetRef::Name("Two"), "Two copy", 2).unwrap();
    wb.copy_sheet(SheetRef::Index(0), "First copy", 0).unwrap();
    j.copy_sheet(SheetRef::Index(0), "First copy", 0).unwrap();
    wb.set_tab_color("Sheet1", None).unwrap();
    j.set_tab_color("Sheet1", None).unwrap();

    assert_eq!(j.sheet_names().unwrap(), ["First copy", "Sheet1", "Two", "Two copy"]);
    assert_eq!(j.defined_names().unwrap(), wb.defined_names().unwrap());
    same_as_sequential(&mut wb, &mut j);
}

#[test]
fn p_no_ops_are_not_logged() {
    let mut j = Journal::from_bytes(p_base()).unwrap();
    j.set_global_defined_name("Total", "Sheet1!$A$1").unwrap();
    j.set_tab_color("Sheet1", Some(0x112233)).unwrap();
    let area = ["Sheet1!$A$1:$B$2".to_owned()];
    j.set_print_references(sheet1(), false, &area).unwrap();
    let seq = j.current_seq();
    j.set_global_defined_name("Total", "Sheet1!$A$1").unwrap();
    j.set_global_defined_name("Absent", "").unwrap();
    j.set_tab_color("Sheet1", Some(0x112233)).unwrap();
    j.set_tab_color("Two", None).unwrap();
    j.set_print_references(sheet1(), false, &area).unwrap();
    j.rename_table("Sales", "Sales").unwrap();
    j.rename_table_column("Sales", "h1", "h1").unwrap();
    assert_eq!(j.current_seq(), seq);
}

/// Each refusal is the sequential call's (its kind), and changes nothing:
/// the bytes are those of a Journal that never saw it, and `current_seq` stays.
#[test]
fn p_refusals_are_the_sequential_ones_and_change_nothing() {
    let bytes = p_base();
    type JCall = fn(&mut Journal) -> ooxml_xlsx::Result<()>;
    type WCall = fn(&mut Workbook) -> ooxml_xlsx::Result<()>;
    let cases: [(&str, JCall, WCall); 15] = [
        ("bad name", |j| j.set_global_defined_name("1bad", "1"), |w| w.set_global_defined_name("1bad", "1")),
        ("scope past the sheets", |j| j.set_defined_name("N", "1", Some(9), None), |w| w.set_defined_name("N", "1", Some(9), None)),
        (
            "second edit of a batch",
            |j| j.set_defined_names([("Ok", "1", None, None), ("2bad", "1", None, None)]),
            |w| w.set_defined_names([("Ok", "1", None, None), ("2bad", "1", None, None)]),
        ),
        ("print refs, no sheet", |j| j.set_print_references(SheetRef::Name("Nope"), true, &[]), |w| {
            w.worksheet_by_name("Nope")?.set_print_references(true, &[])
        }),
        ("tab colour, no sheet", |j| j.set_tab_color("Nope", Some(1)), |w| w.set_tab_color("Nope", Some(1))),
        (
            "tab colour, bad key before the missing sheet",
            |j| j.set_tab_color_attributes("Nope", &[("bogus", "1".into())]),
            |w| w.set_tab_color_attributes("Nope", &[("bogus", "1".into())]),
        ),
        ("rename a missing table", |j| j.rename_table("Nope", "X"), |w| w.rename_table("Nope", "X").map(drop)),
        ("rename to a bad name", |j| j.rename_table("Sales", "1 bad"), |w| w.rename_table("Sales", "1 bad").map(drop)),
        (
            "rename a missing column",
            |j| j.rename_table_column("Sales", "nope", "x"),
            |w| w.rename_table_column("Sales", "nope", "x").map(drop),
        ),
        ("copy to a taken name", |j| j.copy_sheet(sheet1(), "two", 0), |w| w.copy_sheet(sheet1(), "two", 0).map(drop)),
        ("copy a missing sheet", |j| j.copy_sheet(SheetRef::Name("Nope"), "X", 0), |w| {
            w.copy_sheet(SheetRef::Name("Nope"), "X", 0).map(drop)
        }),
        ("copy a position past the end", |j| j.copy_sheet(SheetRef::Index(5), "X", 0), |w| {
            w.copy_sheet(SheetRef::Index(5), "X", 0).map(drop)
        }),
        (
            "copy a missing sheet to a taken name",
            |j| j.copy_sheet(SheetRef::Name("Nope"), "Two", 0),
            |w| w.copy_sheet(SheetRef::Name("Nope"), "Two", 0).map(drop),
        ),
        ("copy past the last position", |j| j.copy_sheet(SheetRef::Name("Nope"), "X", 7), |w| {
            w.copy_sheet(SheetRef::Name("Nope"), "X", 7).map(drop)
        }),
        ("copy a missing sheet to usize::MAX", |j| j.copy_sheet(SheetRef::Name("Nope"), "X", usize::MAX), |w| {
            w.copy_sheet(SheetRef::Name("Nope"), "X", usize::MAX).map(drop)
        }),
    ];
    for (what, jcall, wcall) in cases {
        let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
        let want = wcall(&mut wb).unwrap_err();
        let mut j = Journal::from_bytes(bytes.clone()).unwrap();
        j.write_cells(sheet1(), &[(at(7, 0), CellWrite::Number(1.0))]).unwrap();
        let seq = j.current_seq();
        let got = jcall(&mut j).unwrap_err();
        assert_eq!(got.to_string(), want.to_string(), "{what}");
        assert_eq!(got.kind(), want.kind(), "{what}");
        assert_eq!(j.current_seq(), seq, "{what}");
        let mut clean = Journal::from_bytes(bytes.clone()).unwrap();
        clean.write_cells(sheet1(), &[(at(7, 0), CellWrite::Number(1.0))]).unwrap();
        assert_eq!(j.to_bytes().unwrap(), clean.to_bytes().unwrap(), "{what}: Err => byte-identical");
    }
}

/// The new ops are logged and truncated like every other: a transaction of
/// them rolls back to the entry bytes.
#[test]
fn p_ops_truncate_back_to_the_entry() {
    let bytes = p_base();
    let mut j = Journal::from_bytes(bytes.clone()).unwrap();
    let e = j.current_seq();
    j.set_global_defined_name("Total", "Sheet1!$A$1").unwrap();
    j.set_print_references(sheet1(), true, &["Sheet1!$1:$1".to_owned()]).unwrap();
    j.set_tab_color("Two", Some(0xFF0000)).unwrap();
    j.rename_table("Sales", "Revenue").unwrap();
    j.rename_table_column("Revenue", "h2", "Price").unwrap();
    j.copy_sheet(sheet1(), "Copy", 2).unwrap();
    assert!(j.current_seq() >= e + 6);
    j.truncate(e).unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1", "Two"]);
    assert_eq!(j.to_bytes().unwrap(), Journal::from_bytes(bytes).unwrap().to_bytes().unwrap());
}
