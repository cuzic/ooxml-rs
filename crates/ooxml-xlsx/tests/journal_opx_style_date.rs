//! ADR-0039 G-W1b (`Journal::set_alignment`) and G-W6 (`Journal::write_date`).

use ooxml_xlsx::{Alignment, CellIndex, CellWrite, DateWrite, Error, ExcelDateTime, Journal, SheetRef, Workbook};

fn at(row: u32, col: u32) -> CellIndex {
    CellIndex { row, col }
}

fn sheet1<'a>() -> SheetRef<'a> {
    SheetRef::Name("Sheet1")
}

/// A1 bold with a number format; B1 plain. Created at a fixed time: `Workbook::new` stamps
/// docProps/core.xml with the wall clock, so two calls straddling a second differ (#822).
fn base() -> Vec<u8> {
    let mut wb = Workbook::new_at(std::time::UNIX_EPOCH).unwrap();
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

/// `base()` with `date1904="1"` on the workbook.
fn base_1904() -> Vec<u8> {
    use std::io::{Read, Write};
    let bytes = base();
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut zout = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name == "xl/workbook.xml" {
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains("<workbookPr"), "{text}");
            data = text.replacen("<workbookPr", "<workbookPr date1904=\"1\"", 1).into_bytes();
        }
        zout.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zout.write_all(&data).unwrap();
    }
    zout.finish().unwrap().into_inner()
}

#[test]
fn write_date_uses_the_1904_serial() {
    let mut j = Journal::from_bytes(base_1904()).unwrap();
    assert!(j.date1904().unwrap());
    j.write_date(sheet1(), at(0, 2), DateWrite::DateTime(date()), "yyyy-mm-dd").unwrap();
    let out = j.to_bytes().unwrap();
    let sheet = String::from_utf8(zip_part(&out, "xl/worksheets/sheet1.xml")).unwrap();
    // 2024-01-02 is 45293 in the 1900 system and 43831 in the 1904 system
    assert!(sheet.contains("<v>43831</v>") && !sheet.contains("<v>45293</v>"), "{sheet}");
}

#[test]
fn batch_refusal_after_uncommitted_ops_undoes_only_the_batch() {
    let pre = |j: &mut Journal| {
        j.write_cells(sheet1(), &[(at(3, 0), CellWrite::Number(7.0))]).unwrap();
        j.insert_rows(sheet1(), 1, 1).unwrap();
    };
    let mut reference = Journal::from_bytes(base()).unwrap();
    pre(&mut reference);
    let expected = reference.to_bytes().unwrap();
    let mut j = Journal::from_bytes(base()).unwrap();
    pre(&mut j);
    let seq = j.current_seq();
    assert!(j.set_alignment(sheet1(), &[at(0, 0), at(2, 2), at(u32::MAX, 0)], &center()).is_err());
    assert_eq!(j.current_seq(), seq);
    assert_eq!(j.to_bytes().unwrap(), expected);
}

#[test]
fn truncate_inside_an_alignment_batch_is_refused_and_changes_nothing() {
    let mut j = Journal::from_bytes(base()).unwrap();
    let entry = j.current_seq();
    j.set_alignment(sheet1(), &[at(0, 0), at(0, 1), at(2, 2)], &center()).unwrap();
    assert_eq!(j.current_seq(), entry + 3);
    let whole = j.to_bytes().unwrap();
    let mut k = Journal::from_bytes(base()).unwrap();
    k.set_alignment(sheet1(), &[at(0, 0), at(0, 1), at(2, 2)], &center()).unwrap();
    assert!(matches!(k.truncate(entry + 1), Err(Error::TruncateRefused { .. })));
    assert!(matches!(k.truncate(entry + 2), Err(Error::TruncateRefused { .. })));
    assert_eq!(k.current_seq(), entry + 3);
    assert_eq!(k.to_bytes().unwrap(), whole);
    // the edges of the call are fine
    let mut l = Journal::from_bytes(base()).unwrap();
    l.set_alignment(sheet1(), &[at(0, 0), at(0, 1)], &center()).unwrap();
    l.truncate(entry).unwrap();
}
