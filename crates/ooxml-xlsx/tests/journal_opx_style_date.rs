//! ADR-0039 G-W1b (`Journal::set_alignment`) and G-W6 (`Journal::write_date`).

use ooxml_xlsx::{Alignment, CellIndex, CellWrite, DateWrite, Error, ExcelDateTime, Journal, SheetRef, Workbook};

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

fn sheet1<'a>() -> SheetRef<'a> {
    SheetRef::Name("Sheet1")
}

/// A1 bold with a number format; B1 plain.
fn base() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.write_cells(sheet1(), &[(at(0, 0), CellWrite::Number(1.0)), (at(0, 1), CellWrite::Number(2.0))]).unwrap();
    let mut ws = wb.worksheet_by_index(0).unwrap();
    ws.cell_mut(0, 0).unwrap().set_format(&ooxml_xlsx::Format::new().set_bold().set_num_format("0.00")).unwrap();
    wb.to_bytes().unwrap()
}

fn center() -> Alignment {
    Alignment { horizontal: Some("center".into()), wrap: true, ..Alignment::default() }
}

fn date() -> ExcelDateTime {
    ExcelDateTime::from_ymd(2024, 1, 2).unwrap()
}

#[test]
fn alignment_matches_sequential_and_keeps_other_groups() {
    let bytes = base();
    let mut j = Journal::from_bytes(bytes.clone()).unwrap();
    j.set_alignment(sheet1(), &[at(0, 0), at(0, 1)], &center()).unwrap();
    let mut wb = Workbook::from_bytes(bytes).unwrap();
    let mut ws = wb.worksheet_by_index(0).unwrap();
    ws.cell_mut(0, 0).unwrap().set_alignment(center()).unwrap();
    ws.cell_mut(0, 1).unwrap().set_alignment(center()).unwrap();
    assert_eq!(j.to_bytes().unwrap(), wb.to_bytes().unwrap());
}

#[test]
fn date_with_format_matches_sequential_and_keeps_other_groups() {
    let bytes = base();
    let mut j = Journal::from_bytes(bytes.clone()).unwrap();
    j.write_date(sheet1(), at(0, 0), DateWrite::DateTime(date()), "yyyy-mm-dd").unwrap();
    j.write_date(sheet1(), at(0, 1), DateWrite::Elapsed(1.5), "[h]:mm").unwrap();
    let out = j.to_bytes().unwrap();
    let styles = String::from_utf8(zip_part(&out, "xl/styles.xml")).unwrap();
    assert!(styles.contains("formatCode=\"yyyy-mm-dd\"") && styles.contains("formatCode=\"[h]:mm\""), "{styles}");
    // A1 keeps its bold font: the xf carrying the new numFmt still names fontId 1
    let id = styles.split("formatCode=\"yyyy-mm-dd\"").next().unwrap().rsplit("numFmtId=\"").next().unwrap().split('"').next().unwrap().to_owned();
    let xf = styles.split("<xf ").find(|x| x.contains(&format!("numFmtId=\"{id}\"")) && x.contains("fontId")).unwrap();
    assert!(xf.contains("fontId=\"1\""), "{xf}");
}

fn zip_part(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name(name).unwrap(), &mut out).unwrap();
    out
}

#[test]
fn refusals_leave_the_save_byte_identical() {
    let bytes = base();
    let mut clean = Journal::from_bytes(bytes.clone()).unwrap();
    let expected = clean.to_bytes().unwrap();
    let mut j = Journal::from_bytes(bytes).unwrap();
    // second cell out of range: the first must be undone too
    let bad = at(u32::MAX, 0);
    assert!(j.set_alignment(sheet1(), &[at(0, 0), bad], &center()).is_err());
    assert!(j.set_alignment(SheetRef::Name("Nope"), &[at(0, 0)], &center()).is_err());
    let wrong = Alignment { horizontal: Some("sideways".into()), ..Alignment::default() };
    assert!(j.set_alignment(sheet1(), &[at(0, 0)], &wrong).is_err());
    assert!(j.write_date(sheet1(), bad, DateWrite::DateTime(date()), "yyyy").is_err());
    assert!(j.write_date(sheet1(), at(0, 0), DateWrite::Elapsed(-1.0), "[h]").is_err());
    assert!(j.write_date(SheetRef::Name("Nope"), at(0, 0), DateWrite::Elapsed(1.0), "[h]").is_err());
    assert!(matches!(j.write_date(sheet1(), at(0, 0), DateWrite::Elapsed(f64::NAN), "[h]"), Err(Error::InvalidArgument { .. })));
    assert_eq!(j.to_bytes().unwrap(), expected);
}
