//! PR #50 review round 1: regression tests for M1–M4 and m1–m8 (the
//! reviewer's probes P1–P8 and the mutants that survived: R01, R07, R11,
//! R12, R13, R14, R15, R17, R18, R20, R22).

mod common;

use common::*;
use ooxml_xlsx::{Color, Error, ExcelDateTime, Fill, Font, Format, Tint, Workbook};

fn base() -> Vec<u8> {
    Workbook::new().unwrap().to_bytes().unwrap()
}

fn styles(b: &[u8]) -> String {
    text(b, "xl/styles.xml")
}

fn with_styles(s: &str) -> Vec<u8> {
    p1::with_part(&base(), "xl/styles.xml", s)
}

fn with_sheet(b: &[u8], body: &str) -> Vec<u8> {
    p1::with_part(b, "xl/worksheets/sheet1.xml", &format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{body}</worksheet>"#))
}

fn table<'s>(s: &'s str, name: &str) -> &'s str {
    let a = s.find(&format!("<{name}")).unwrap_or_else(|| panic!("no {name} in {s}"));
    let end = format!("</{name}>");
    let b = s[a..].find(&end).map_or_else(|| s[a..].find("/>").unwrap() + 2, |i| i + end.len()) + a;
    &s[a..b]
}

fn write(input: &[u8], at: (u32, u32), f: &Format) -> ooxml_xlsx::Result<Vec<u8>> {
    let mut wb = Workbook::from_bytes(input.to_vec()).unwrap();
    wb.worksheet().unwrap().cell_mut(at.0, at.1).unwrap().set_number_with_format(1.0, f)?;
    Ok(wb.to_bytes().unwrap())
}

const FONT0: &str = r#"<font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
const XF0: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#;

// ------------------------------------------------------------ M1

#[test]
fn m1_datetime_values_are_always_valid() {
    // the fields are private: impossible dates cannot be built
    assert!(ExcelDateTime::from_ymd(2026, 2, 31).is_none());
    assert!(ExcelDateTime::from_ymd_hms(2026, 2, 1, 99, 0, 0.0).is_none());
    assert!(ExcelDateTime::from_ymd_hms(2026, 2, 1, 0, 0, f64::NAN).is_none());
    let mut wb = Workbook::from_bytes(base()).unwrap();
    let d = ExcelDateTime::from_ymd_hms(2026, 2, 28, 23, 59, 59.5).unwrap();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_datetime(d).unwrap();
    let xml = sheet_xml(&wb.to_bytes().unwrap());
    assert!(!xml.contains("NaN") && xml.contains("<v>46081.99"), "{xml}");
    assert_eq!((d.year(), d.month(), d.day(), d.hour(), d.minute(), d.second()), (Some(2026), 2, 28, 23, 59, 59.5));
}

// ------------------------------------------------------------ M2, m1, m2, m3

#[test]
fn m2_builtin_ids_from_164_are_refused() {
    for id in [164, 165, 999] {
        let e = write(&base(), (0, 0), &Format::new().set_num_format_index(id));
        assert!(matches!(e, Err(Error::InvalidFormat(_))), "{id}: {e:?}");
    }
    // the reviewer's P8: no later custom id gives A1's id a meaning
    let out = write(&base(), (0, 0), &Format::new().set_num_format_index(5)).unwrap();
    assert!(table(&styles(&out), "cellXfs").contains(r#"numFmtId="5""#));
}

#[test]
fn m1_locale_dependent_codes_are_not_mapped_to_14_or_22() {
    let out = write(&base(), (0, 0), &Format::new().set_num_format("mm-dd-yy")).unwrap();
    let s = styles(&out);
    assert!(table(&s, "numFmts").contains(r#"numFmtId="164" formatCode="mm-dd-yy""#), "{s}");
    let out = write(&base(), (0, 0), &Format::new().set_num_format("m/d/yy h:mm")).unwrap();
    assert!(styles(&out).contains(r#"formatCode="m/d/yy h:mm""#));
    // an explicit built-in 14 is still allowed
    let out = write(&base(), (0, 0), &Format::new().set_num_format_index(14)).unwrap();
    assert!(table(&styles(&out), "cellXfs").contains(r#"numFmtId="14""#));
}

#[test]
fn m2_general_is_refused_when_id_0_is_redefined_and_m3_date_falls_back() {
    let s = styles(&base()).replace("<fonts", r#"<numFmts count="2"><numFmt numFmtId="0" formatCode="@"/><numFmt numFmtId="14" formatCode="yyyy/m/d"/></numFmts><fonts"#);
    let input = with_styles(&s);
    let e = write(&input, (0, 0), &Format { num_format: Some(ooxml_xlsx::NumFormat::General), ..Format::new() });
    assert!(matches!(e, Err(Error::BuiltinNumFormatRedefined { id: 0 })), "{e:?}");
    let out = write(&input, (0, 0), &Format::date()).unwrap();
    assert!(styles(&out).contains(r#"formatCode="yyyy-mm-dd""#), "Format::date() falls back to yyyy-mm-dd when 14 is redefined");
}

// ------------------------------------------------------------ M3

#[test]
fn m3_japanese_default_font_is_kept() {
    let jp = r#"<font><sz val="11"/><color theme="1"/><name val="游ゴシック"/><family val="2"/><charset val="128"/><scheme val="minor"/></font>"#;
    let input = with_styles(&styles(&base()).replacen(FONT0, jp, 1));
    let mut wb = Workbook::from_bytes(input).unwrap();
    let f = wb.default_font().unwrap().expect("expressible with charset");
    assert_eq!((f.name.as_str(), f.charset), ("游ゴシック", Some(128)));
    let bold = Format::with_default_font_of(&mut wb).unwrap().set_bold();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_number_with_format(1.0, &bold).unwrap();
    let out = wb.to_bytes().unwrap();
    let fonts = table(&styles(&out), "fonts").to_owned();
    assert!(fonts.ends_with(r#"<font><b/><sz val="11"/><color theme="1"/><name val="游ゴシック"/><family val="2"/><charset val="128"/><scheme val="minor"/></font></fonts>"#), "{fonts}");
    // the unchanged default font is reused byte for byte
    let mut wb = Workbook::from_bytes(out.clone()).unwrap();
    let same = Format::with_default_font_of(&mut wb).unwrap();
    wb.worksheet().unwrap().cell_mut(1, 0).unwrap().set_number_with_format(1.0, &same).unwrap();
    assert_eq!(table(&styles(&wb.to_bytes().unwrap()), "fonts"), fonts);
}

// ------------------------------------------------------------ M4

#[test]
fn m4_missing_cells_start_from_the_row_or_column_style() {
    let s = styles(&base())
        .replacen(r#"<fonts count="1">"#, r#"<fonts count="2">"#, 1)
        .replacen("</fonts>", r#"<font><b/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts>"#, 1)
        .replacen(&format!(r#"<cellXfs count="1">{XF0}</cellXfs>"#), &format!(r#"<cellXfs count="2">{XF0}<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs>"#), 1);
    let input = with_sheet(&with_styles(&s), r#"<cols><col min="2" max="2" width="9" style="1" customWidth="1"/></cols><sheetData><row r="1" s="1" customFormat="1"><c r="A1"><v>1</v></c></row><row r="7" s="1"><c r="A7"><v>1</v></c></row></sheetData>"#);
    let mut wb = Workbook::from_bytes(input).unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(4, 1).unwrap().set_num_format("0.00").unwrap(); // B5: column style 1
        ws.cell_mut(0, 3).unwrap().set_num_format("0.0").unwrap(); // D1: row style 1 (customFormat)
        ws.cell_mut(6, 3).unwrap().set_num_format("0.000").unwrap(); // D7: row s without customFormat: xf 0
    }
    let out = wb.to_bytes().unwrap();
    let xml = sheet_xml(&out);
    let s_of = |r: &str| {
        let a = xml.find(&format!(r#"<c r="{r}""#)).unwrap();
        let t = &xml[a..a + xml[a..].find('>').unwrap()];
        t.split(r#"s=""#).nth(1).map(|v| v[..v.find('"').unwrap()].parse::<usize>().unwrap()).unwrap()
    };
    let st = styles(&out);
    let xfs: Vec<&str> = table(&st, "cellXfs").split("<xf ").skip(1).collect();
    assert!(xfs[s_of("B5")].contains(r#"fontId="1""#), "B5 keeps the column's bold: {}", xfs[s_of("B5")]);
    assert!(xfs[s_of("D1")].contains(r#"fontId="1""#), "D1 keeps the row's bold: {}", xfs[s_of("D1")]);
    assert!(xfs[s_of("D7")].contains(r#"fontId="0""#), "a row s without customFormat is not applied: {}", xfs[s_of("D7")]);
}

// ------------------------------------------------------------ M4b

/// Owner decision 2026-11-30 (oracle 1 seed `14c6073e…`, J0): like Excel, an
/// existing cell without `s` shows xf 0, so a preserving op (`set_datetime`,
/// a patch) derives from xf 0, never from the row/column default. Only a
/// missing cell starts from the row/column default (M4 above).
fn m4b_workbook(styled_row: bool, s_less: &[(u32, u32, f64)]) -> Workbook {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(0, 0)
            .unwrap()
            .set_number_with_format(
                1.0,
                &Format::new().set_bold().set_background_color(Color::rgb(0xFF0000)),
            )
            .unwrap();
        // the s-less cells exist before the row/column gets its style, so
        // they are written without `s` (a value write that creates a cell
        // under a default writes the default: owner decision 2026-12-01)
        for &(r, c, v) in s_less {
            ws.cell_mut(r, c).unwrap().set_number(v).unwrap();
        }
        if styled_row {
            ws.set_row_style_index(5, 1).unwrap();
        } else {
            ws.set_column_style_index(1, 1, 1).unwrap();
        }
    }
    wb
}

fn m4b_xfs(out: &[u8]) -> Vec<String> {
    table(&styles(out), "cellXfs").split("<xf ").skip(1).map(str::to_owned).collect()
}

fn m4b_s_of(out: &[u8], r: &str) -> usize {
    let xml = sheet_xml(out);
    let a = xml.find(&format!(r#"<c r="{r}""#)).unwrap();
    let t = &xml[a..a + xml[a..].find('>').unwrap()];
    t.split(r#"s=""#).nth(1).map(|v| v[..v.find('"').unwrap()].parse::<usize>().unwrap()).unwrap()
}

#[test]
fn m4b_s_less_cells_in_a_styled_row_derive_from_xf0() {
    let d = ExcelDateTime::from_ymd(2024, 1, 2).unwrap();
    let mut wb = m4b_workbook(true, &[(5, 1, 1.0), (5, 2, 2.0)]); // s-less B6, C6
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(5, 1).unwrap().set_datetime(d).unwrap();
        ws.cell_mut(5, 2).unwrap().set_num_format("0.000").unwrap();
        ws.cell_mut(5, 3).unwrap().set_datetime(d).unwrap(); // missing D6
    }
    let out = wb.to_bytes().unwrap();
    let xfs = m4b_xfs(&out);
    let b6 = &xfs[m4b_s_of(&out, "B6")];
    assert!(b6.contains(r#"numFmtId="14""#), "a date format: {b6}");
    for (id, group) in [("fontId=\"0\"", "font"), ("fillId=\"0\"", "fill"), ("borderId=\"0\"", "border")] {
        assert!(b6.contains(id), "no row {group} inherited: {b6}");
    }
    assert!(!b6.contains("fontId=\"1\"") && !b6.contains("fillId=\"1\""), "from xf 0, not the row style: {b6}");
    let c6 = &xfs[m4b_s_of(&out, "C6")];
    assert!(c6.contains(r#"fontId="0""#) && c6.contains(r#"fillId="0""#), "the patch starts from xf 0: {c6}");
    assert!(styles(&out).contains(r#"formatCode="0.000""#));
    let d6 = &xfs[m4b_s_of(&out, "D6")];
    assert!(d6.contains(r#"numFmtId="14""#) && d6.contains(r#"fontId="1""#), "a missing cell keeps the row default: {d6}");
}

#[test]
fn m4b_s_less_cells_in_a_styled_column_derive_from_xf0() {
    let d = ExcelDateTime::from_ymd(2024, 1, 2).unwrap();
    let mut wb = m4b_workbook(false, &[(4, 1, 1.0), (3, 1, 2.0)]); // s-less B5, B4
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(4, 1).unwrap().set_datetime(d).unwrap();
        ws.cell_mut(3, 1).unwrap().set_num_format("0.0000").unwrap();
        ws.cell_mut(6, 1).unwrap().set_datetime(d).unwrap(); // missing B7
    }
    let out = wb.to_bytes().unwrap();
    let xfs = m4b_xfs(&out);
    let b5 = &xfs[m4b_s_of(&out, "B5")];
    assert!(b5.contains(r#"numFmtId="14""#), "a date format: {b5}");
    for (id, group) in [("fontId=\"0\"", "font"), ("fillId=\"0\"", "fill"), ("borderId=\"0\"", "border")] {
        assert!(b5.contains(id), "no column {group} inherited: {b5}");
    }
    assert!(!b5.contains("fontId=\"1\"") && !b5.contains("fillId=\"1\""), "from xf 0, not the column style: {b5}");
    let b4 = &xfs[m4b_s_of(&out, "B4")];
    assert!(b4.contains(r#"fontId="0""#) && b4.contains(r#"fillId="0""#), "the patch starts from xf 0: {b4}");
    assert!(styles(&out).contains(r#"formatCode="0.0000""#));
    let b7 = &xfs[m4b_s_of(&out, "B7")];
    assert!(b7.contains(r#"numFmtId="14""#) && b7.contains(r#"fontId="1""#), "a missing cell keeps the column default: {b7}");
}

/// Reads match the writes (owner decision 2026-11-30, J0 reads): an existing
/// cell without `s` reads xf 0, like Excel. `styled` selects the workbook
/// with the styled row (`m4b_workbook(true)`) or the styled column; `(r, c)`
/// is an s-less cell under that default, `(pr, pc)` one outside it.
fn m4b_reads_use_xf0(styled: bool, r: u32, c: u32, pr: u32, pc: u32) {
    let mut wb = m4b_workbook(styled, &[(r, c, 1.0), (pr, pc, 2.0)]);
    {
        let mut ws = wb.worksheet().unwrap();
        // the cell under the default reads exactly like one outside it
        assert_eq!(ws.cell_font(r, c).unwrap(), ws.cell_font(pr, pc).unwrap());
        assert_eq!(ws.cell_fill(r, c).unwrap(), ws.cell_fill(pr, pc).unwrap());
        assert_eq!(ws.number_format(r, c).unwrap(), ws.number_format(pr, pc).unwrap());
        // and that is xf 0: not bold, no red fill, General
        assert!(!ws.cell_font(r, c).unwrap().unwrap().bold);
        assert_ne!(ws.cell_fill(r, c).unwrap(), ws.cell_fill(0, 0).unwrap());
        assert_eq!(ws.number_format(r, c).unwrap(), None);
        // a missing cell still reads as missing, whatever the default
        for (mr, mc) in [(r, c + 5), (pr + 7, pc)] {
            assert_eq!(ws.cell_font(mr, mc).unwrap(), None);
            assert_eq!(ws.cell_fill(mr, mc).unwrap(), None);
            assert_eq!(ws.number_format(mr, mc).unwrap(), None);
            assert!(ws.cell_alignment(mr, mc).unwrap().is_empty());
            assert_eq!(ws.format(mr, mc).unwrap(), None);
        }
        // writes and reads agree: General stays General under a patch
        assert_eq!(ws.number_format(r, c).unwrap(), None);
        ws.cell_mut(r, c).unwrap().set_font(&Font { bold: true, ..Font::default() }).unwrap();
        assert_eq!(ws.number_format(r, c).unwrap(), None);
        assert!(ws.cell_font(r, c).unwrap().unwrap().bold);
    }
}

#[test]
fn m4b_reads_of_s_less_cells_in_a_styled_row_use_xf0() {
    m4b_reads_use_xf0(true, 5, 1, 1, 1);
}

#[test]
fn m4b_reads_of_s_less_cells_in_a_styled_column_use_xf0() {
    m4b_reads_use_xf0(false, 4, 1, 3, 3);
}

// ------------------------------------------------------------ M2 (PR #182 round 1)

/// An existing follower without `s` shows xf 0, so it is reset like one with
/// `s="0"`; an absent one already shows the row default.
#[test]
fn reset_merge_follower_styles_resets_an_existing_s_less_follower() {
    let mut wb = m4b_workbook(true, &[(5, 2, 1.0), (5, 3, 2.0)]); // s-less C6, D6
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(5, 3).unwrap().set_style_index(0).unwrap(); // D6: s="0"
        ws.merge_preserving_covered_values("B6:E6").unwrap();
        ws.reset_merge_follower_styles(ooxml_xlsx::CellRange::parse("B6:E6").unwrap()).unwrap();
    }
    let out = wb.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(out).unwrap();
    let mut ws = wb.worksheet().unwrap();
    for col in [2, 3] {
        assert_eq!(ws.effective_cell_style_index(5, col).unwrap(), Some(1), "follower col {col}");
    }
    // E6 has no cell element: it shows the row default, which is the same style
    assert_eq!(ws.effective_cell_style_index(5, 4).unwrap(), None);
    assert_eq!(ws.row_style_index(5).unwrap(), Some(1));
    assert!(ws.cell_font(5, 2).unwrap().unwrap().bold, "C6 shows the row style");
}

// ------------------------------------------------------------ M1 (PR #182 round 1)

/// Owner decision 2026-12-01: a value write that creates a cell writes the
/// row/column default as `s` (Excel, ExcelJS); an existing cell keeps its `s`.
#[test]
fn m1_value_writes_that_create_a_cell_write_the_row_or_column_default() {
    use ooxml_xlsx::{CellIndex, CellWrite};
    for styled_row in [true, false] {
        let mut wb = m4b_workbook(styled_row, &[]);
        let (a, b, c) = if styled_row { ((5, 1), (5, 2), (5, 3)) } else { ((3, 1), (4, 1), (5, 1)) };
        {
            let mut ws = wb.worksheet().unwrap();
            ws.cell_mut(a.0, a.1).unwrap().set_number(1.0).unwrap();
            ws.write_cells(&[(CellIndex { row: b.0, col: b.1 }, CellWrite::Number(2.0))]).unwrap();
            ws.cell_mut(c.0, c.1).unwrap().set_string("x").unwrap();
            for (r, col) in [a, b, c] {
                assert_eq!(ws.effective_cell_style_index(r, col).unwrap(), Some(1), "{r},{col}");
                assert!(ws.cell_font(r, col).unwrap().unwrap().bold);
            }
        }
        let out = wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(out.clone()).unwrap();
        let ws = wb.worksheet().unwrap();
        for (r, col) in [a, b, c] {
            assert_eq!(ws.cell(r, col).unwrap().unwrap().style_index().unwrap(), 1);
        }
        // a cell outside the default gets no `s`, and a rewrite keeps `s`
        let mut wb = Workbook::from_bytes(out).unwrap();
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(a.0, a.1).unwrap().set_number(9.0).unwrap();
        ws.cell_mut(10, 10).unwrap().set_number(1.0).unwrap();
        assert_eq!(ws.cell(a.0, a.1).unwrap().unwrap().style_index().unwrap(), 1);
        assert_eq!(ws.cell(10, 10).unwrap().unwrap().raw().attr(ooxml_schema::sml::Cell::ATTR_S), None);
    }
}

// ------------------------------------------------------------ m4

#[test]
fn m4_more_values_are_validated() {
    let long = "x".repeat(32);
    let cases = [
        Format::new().set_num_format(""),
        Format::new().set_font_color(Color::Theme { index: 12, tint: Tint::NONE }),
        Format::new().set_font_name(&long),
        Format { font: Some(Font { family: Some(15), ..Font::default() }), ..Format::new() },
        Format { alignment: Some(ooxml_xlsx::Alignment { indent: Some(251), ..Default::default() }), ..Format::new() },
        Format { fill: Some(Fill::Pattern { pattern: "solid".into(), fg: Some(Color::Theme { index: 40, tint: Tint::NONE }), bg: None }), ..Format::new() },
    ];
    for f in cases {
        let e = write(&base(), (0, 0), &f);
        assert!(matches!(e, Err(Error::InvalidFormat(_))), "{f:?}: {e:?}");
    }
    write(&base(), (0, 0), &Format::new().set_font_name(&"x".repeat(31))).unwrap();
}

// ------------------------------------------------------------ m5

#[test]
fn m5_is_date_is_a_read() {
    // no styles part: false, not NoStylesPart
    let input = p1::book(&[("S", r#"<row r="1"><c r="A1" s="1"><v>1</v></c></row>"#)], "", "");
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    assert!(!wb.worksheet().unwrap().is_date(0, 0).unwrap());
    // with styles: no registry activation, so a part the numFmtId scan
    // cannot decode does not matter for reading
    let mut wb = Workbook::from_bytes(base()).unwrap();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_datetime(ExcelDateTime::from_ymd(2026, 1, 1).unwrap()).unwrap();
    let out = wb.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(out.clone()).unwrap();
    assert!(wb.worksheet().unwrap().is_date(0, 0).unwrap());
    assert_l1_except(&out, &wb.to_bytes().unwrap(), &[]);
}

// ------------------------------------------------------------ m6, R14, R15

#[test]
fn m6_default_style_inside_alternate_content_is_refused() {
    let csx = r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#;
    let ac = r#"<cellStyleXfs count="1"><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x14"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></mc:Choice><mc:Fallback><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></mc:Fallback></mc:AlternateContent></cellStyleXfs>"#;
    let input = with_styles(&styles(&base()).replacen(csx, ac, 1));
    let e = write(&input, (0, 0), &Format::new().set_bold());
    assert!(matches!(e, Err(Error::NotExpressible(_))), "{e:?}");
}

#[test]
fn r14_r15_unset_groups_inherit_cell_style_xfs_0_not_cell_xfs_0() {
    let csx = r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#;
    let s = styles(&base())
        .replacen(r#"<fonts count="1">"#, r#"<fonts count="2">"#, 1)
        .replacen("</fonts>", r#"<font><sz val="10"/><name val="Arial"/><family val="2"/></font></fonts>"#, 1)
        .replacen(csx, r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="1" fillId="0" borderId="0"><alignment vertical="center"/></xf></cellStyleXfs>"#, 1);
    let out = write(&with_styles(&s), (0, 0), &Format::new().set_num_format("0.0")).unwrap();
    let st = styles(&out);
    assert!(table(&st, "cellXfs").ends_with(r#"<xf numFmtId="164" fontId="1" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"><alignment vertical="center"/></xf></cellXfs>"#), "{st}");
}

// ------------------------------------------------------------ m7, R11

#[test]
fn m7_r11_numfmtid_scan_decodes_references_and_utf16() {
    let mut pkg = ooxml_core::Package::from_bytes(base()).unwrap();
    pkg.set_part("xl/worksheets/sheet1.xml", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/><extLst><ext uri="u"><x numFmtId="&#49;70"/></ext></extLst></worksheet>"#.to_vec()).unwrap();
    let out = write(&pkg.to_bytes().unwrap(), (0, 0), &Format::new().set_num_format("0.0")).unwrap();
    assert!(styles(&out).contains(r#"numFmtId="171""#), "{}", styles(&out));
    // a UTF-16 part (here the theme, which the workbook never parses) is
    // decoded, not skipped
    let utf16 = r#"<?xml version="1.0" encoding="UTF-16"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><x numFmtId="300"/></a:theme>"#;
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(utf16.encode_utf16().flat_map(u16::to_le_bytes));
    let mut pkg = ooxml_core::Package::from_bytes(base()).unwrap();
    pkg.set_part("xl/theme/theme1.xml", bytes).unwrap();
    let out = write(&pkg.to_bytes().unwrap(), (0, 0), &Format::new().set_num_format("0.0")).unwrap();
    assert!(styles(&out).contains(r#"numFmtId="301""#), "{}", styles(&out));
}

// ------------------------------------------------------------ R01, R22: limits

#[test]
fn r01_a_table_may_reach_its_limit() {
    let fonts: String = (0..511).map(|i| FONT0.replace(r#"val="11""#, &format!(r#"val="{}""#, 8 + i % 300))).collect();
    let s = styles(&base()).replacen(&format!(r#"<fonts count="1">{FONT0}</fonts>"#), &format!(r#"<fonts count="511">{fonts}</fonts>"#), 1);
    let out = write(&with_styles(&s), (0, 0), &Format::new().set_font_name("Arial")).expect("the 512th font is allowed");
    assert!(table(&styles(&out), "fonts").starts_with(r#"<fonts count="512">"#));
}

#[test]
fn r22_the_cell_format_limit_counts_cell_style_xfs() {
    let csx = r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#;
    let many: String = (0..65_489).map(|_| r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#).collect();
    let s = styles(&base()).replacen(csx, &format!(r#"<cellStyleXfs count="65489">{many}</cellStyleXfs>"#), 1);
    // cellXfs 1 + cellStyleXfs 65,489 = 65,490: one more xf is too many
    let e = write(&with_styles(&s), (0, 0), &Format::new().set_bold());
    assert!(matches!(e, Err(Error::StyleTableFull { ref table, .. }) if table == "cellXfs+cellStyleXfs"), "{e:?}");
}

// ------------------------------------------------------------ R07, R12, R13

#[test]
fn r07_alternate_content_without_fallback_is_not_index_stable() {
    let ac = format!(r#"<cellXfs count="2">{XF0}<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x14">{XF0}</mc:Choice></mc:AlternateContent></cellXfs>"#);
    let input = with_styles(&styles(&base()).replacen(&format!(r#"<cellXfs count="1">{XF0}</cellXfs>"#), &ac, 1));
    let mut wb = Workbook::from_bytes(input).unwrap();
    let e = wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_style_index(0);
    assert!(matches!(e, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))), "{e:?}");
}

#[test]
fn r12_cell_style_xfs_references_count_as_dangling() {
    let csx = r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#;
    let s = styles(&base()).replacen(csx, r#"<cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/></cellStyleXfs>"#, 1);
    let e = write(&with_styles(&s), (0, 0), &Format::new().set_bold());
    assert!(matches!(e, Err(Error::DanglingReference { ref table, index: 1 }) if table == "fonts"), "{e:?}");
}

#[test]
fn r13_fills_0_is_reused_only_as_the_canonical_none_fill() {
    // fills[0] holds exactly the canonical yellow fill: still not a reuse
    // target for yellow (index 0 means "no fill" to readers; ADR-0006 n4)
    let yellow = r#"<fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/></patternFill></fill>"#;
    let s = styles(&base()).replacen(r#"<fill><patternFill patternType="none"/></fill>"#, yellow, 1);
    let out = write(&with_styles(&s), (0, 0), &Format::new().set_background_color(Color::rgb(0xFFFF00))).unwrap();
    let st = styles(&out);
    assert!(table(&st, "fills").starts_with(r#"<fills count="3">"#), "{st}");
    assert!(table(&st, "cellXfs").contains(r#"fillId="2""#), "{st}");
}

// ------------------------------------------------------------ R17, R18: absent counts stay absent

#[test]
fn r17_r18_absent_count_attributes_stay_absent() {
    let input = p1::with_part(&base(), "xl/sharedStrings.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="0"/>"#);
    let s = styles(&input).replacen(r#"<fonts count="1">"#, "<fonts>", 1);
    let input = p1::with_part(&input, "xl/styles.xml", &s);
    let mut wb = Workbook::from_bytes(input).unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(0, 0).unwrap().set_string("x").unwrap();
        ws.cell_mut(0, 1).unwrap().set_number_with_format(1.0, &Format::new().set_bold()).unwrap();
    }
    let out = wb.to_bytes().unwrap();
    let sst = text(&out, "xl/sharedStrings.xml");
    assert!(sst.contains(r#"uniqueCount="1""#) && !sst.contains(" count="), "{sst}");
    assert!(table(&styles(&out), "fonts").starts_with("<fonts><font>"), "{}", styles(&out));
}

// ------------------------------------------------------------ R20

#[test]
fn r20_date1904_true_is_accepted() {
    let wbx = text(&base(), "xl/workbook.xml").replacen("<workbookPr ", r#"<workbookPr date1904="true" "#, 1);
    let mut wb = Workbook::from_bytes(p1::with_part(&base(), "xl/workbook.xml", &wbx)).unwrap();
    assert!(wb.date1904().unwrap());
}

// ------------------------------------------------------------ review round 2

/// m3 (X16–X18): the style-sensitivity cache is dropped when a formula is
/// written (false → true) and when one is removed (true → false).
#[test]
fn round2_style_sensitivity_follows_formula_writes_and_removals() {
    let b1 = r#"<c r="B1"><f>A1*3</f><v>3</v></c>"#;
    let sheet = |extra: &str| with_sheet(&base(), &format!(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c>{b1}{extra}</row></sheetData>"#));
    let bold = Format::new().set_bold();
    // false → true: a CELL formula written in the session
    let mut wb = Workbook::from_bytes(sheet("")).unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(0, 0).unwrap().set_format(&bold).unwrap();
    }
    assert!(sheet_xml(&wb.to_bytes().unwrap()).contains(b1), "not sensitive yet: B1 keeps its cache");
    {
        let mut ws = wb.worksheet().unwrap();
        ws.cell_mut(0, 2).unwrap().set_formula(r#"CELL("format",A1)"#).unwrap();
        ws.cell_mut(0, 0).unwrap().set_format(&Format::new().set_italic()).unwrap();
    }
    let xml = sheet_xml(&wb.to_bytes().unwrap());
    assert!(xml.contains(r#"<c r="B1"><f>A1*3</f></c>"#), "now sensitive: B1 loses its cache: {xml}");
    // true → false: the CELL formula removed in the session
    let cell = r#"<c r="C1"><f>CELL("format",A1)</f><v>G</v></c>"#;
    let mut wb = Workbook::from_bytes(sheet(cell)).unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        // computes the cache (true) with a style-only write that has no dependents
        ws.cell_mut(9, 9).unwrap().set_format(&bold).unwrap();
        ws.cell_mut(0, 2).unwrap().remove_formula().unwrap();
        ws.cell_mut(0, 0).unwrap().set_format(&bold).unwrap();
    }
    let xml = sheet_xml(&wb.to_bytes().unwrap());
    assert!(xml.contains(b1), "no longer sensitive: B1 keeps its cache: {xml}");
}

/// m3 (X06, X07, X09, X10): condense, extend and vertAlign are read from
/// the default font and written back in canonical form.
#[test]
fn round2_font_flags_round_trip() {
    let f = r#"<font><condense/><extend/><vertAlign val="superscript"/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
    let input = with_styles(&styles(&base()).replacen(FONT0, f, 1));
    let mut wb = Workbook::from_bytes(input).unwrap();
    let font = wb.default_font().unwrap().expect("expressible");
    assert!(font.condense && font.extend && font.vert_align == Some(ooxml_xlsx::VertAlign::Superscript), "{font:?}");
    let same = Format::with_default_font_of(&mut wb).unwrap();
    wb.worksheet().unwrap().cell_mut(0, 0).unwrap().set_number_with_format(1.0, &same).unwrap();
    let out = wb.to_bytes().unwrap();
    assert!(table(&styles(&out), "fonts").starts_with(r#"<fonts count="1">"#), "font 0 reused byte for byte: {}", styles(&out));
    let out = write(&base(), (0, 0), &Format::new().set_font_script(ooxml_xlsx::VertAlign::Subscript)).unwrap();
    assert!(table(&styles(&out), "fonts").contains(r#"<vertAlign val="subscript"/><sz val="11"/>"#), "{}", styles(&out));
}

/// m3 (X28): `is_date` reads a custom code without activating the registry.
#[test]
fn round2_is_date_reads_custom_codes() {
    let s = styles(&base())
        .replace("<fonts", r#"<numFmts count="2"><numFmt numFmtId="164" formatCode="yyyy/m/d"/><numFmt numFmtId="165" formatCode="0.00"/></numFmts><fonts"#)
        .replacen(&format!(r#"<cellXfs count="1">{XF0}</cellXfs>"#), &format!(r#"<cellXfs count="3">{XF0}<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#), 1);
    let input = with_sheet(&with_styles(&s), r#"<sheetData><row r="1"><c r="A1" s="1"><v>46000</v></c><c r="B1" s="2"><v>46000</v></c></row></sheetData>"#);
    let mut wb = Workbook::from_bytes(input).unwrap();
    let mut ws = wb.worksheet().unwrap();
    assert!(ws.is_date(0, 0).unwrap());
    assert!(!ws.is_date(0, 1).unwrap());
}

/// m3 (X29): a `cellStyleXfs` that is not index-stable (an AC without a
/// Fallback) makes the Normal style unreadable: no fallback to cellXfs[0].
#[test]
fn round2_unstable_cell_style_xfs_is_refused() {
    let csx = r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#;
    let ac = r#"<cellStyleXfs count="1"><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x14"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></mc:Choice></mc:AlternateContent></cellStyleXfs>"#;
    let input = with_styles(&styles(&base()).replacen(csx, ac, 1));
    let e = write(&input, (0, 0), &Format::new().set_bold());
    assert!(matches!(e, Err(Error::NotExpressible(_))), "{e:?}");
}

/// m4: a row with `customFormat="1"` and no `s` shows style 0, not the
/// column's style.
#[test]
fn round2_custom_format_row_without_s_is_style_0() {
    let s = styles(&base())
        .replacen(r#"<fonts count="1">"#, r#"<fonts count="2">"#, 1)
        .replacen("</fonts>", r#"<font><b/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts>"#, 1)
        .replacen(&format!(r#"<cellXfs count="1">{XF0}</cellXfs>"#), &format!(r#"<cellXfs count="2">{XF0}<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs>"#), 1);
    let input = with_sheet(&with_styles(&s), r#"<cols><col min="2" max="2" width="9" style="1" customWidth="1"/></cols><sheetData><row r="1" customFormat="1"><c r="A1"><v>1</v></c></row></sheetData>"#);
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.worksheet().unwrap().cell_mut(0, 1).unwrap().set_num_format("0.0").unwrap();
    let out = wb.to_bytes().unwrap();
    assert!(table(&styles(&out), "cellXfs").ends_with(r#"<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#), "{}", styles(&out));
}

// A custom format plus a set of cell XFs with exactly the supplied lexical IDs.
fn num_fmt_id_book(ids: &[Option<&str>], layout: &str) -> Vec<u8> {
    use std::fmt::Write;
    let mut xfs = XF0.to_owned();
    for id in ids {
        xfs.push_str("<xf");
        if let Some(id) = id {
            write!(xfs, r#" numFmtId="{id}""#).unwrap();
        }
        xfs.push_str(r#" fontId="0" fillId="0" borderId="0" xfId="0"/>"#);
    }
    let plain = styles(&base());
    let old_xfs = format!(r#"<cellXfs count="1">{XF0}</cellXfs>"#);
    assert!(plain.contains(&old_xfs), "template cell formats");
    let new_xfs = format!(r#"<cellXfs count="{}">{xfs}</cellXfs>"#, ids.len() + 1);
    let custom = r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy/m/d"/></numFmts>"#;
    let styles = plain
        .replacen(&old_xfs, &new_xfs, 1)
        .replacen("<fonts", &format!("{custom}<fonts"), 1);
    with_sheet(&with_styles(&styles), layout)
}

#[test]
fn spaced_num_fmt_id_reads_match_before_and_after_registry_activation() {
    let styles_part = "xl/styles.xml";
    let num_fmt_ids = [Some(" 164 "), Some("&#x9;164&#xA;"), Some(" 14 "), Some("164"), None, Some("999"), Some("unknown")];
    let input = num_fmt_id_book(
        &num_fmt_ids,
        r#"<sheetData><row r="1"><c r="A1" s="1"><v>61</v></c><c r="B1" s="2"><v>61</v></c><c r="C1" s="3"><v>61</v></c><c r="D1" s="4"><v>61</v></c><c r="E1" s="5"><v>61</v></c><c r="F1" s="6"><v>61</v></c><c r="G1" s="7"><v>61</v></c></row></sheetData>"#,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let read = |wb: &mut Workbook| {
        let mut ws = wb.worksheet().unwrap();
        let cases = [
            (Some(164), Some("yyyy/m/d"), true),
            (Some(164), Some("yyyy/m/d"), true),
            (Some(14), None, true),
            (Some(164), Some("yyyy/m/d"), true),
            (None, None, false),
            (Some(999), None, false),
            (None, None, false),
        ];
        for (col, (id, custom, is_date)) in cases.into_iter().enumerate() {
            let col = col as u32;
            assert_eq!(
                ws.number_format_parts(0, col).unwrap(),
                (id, custom.map(str::to_owned)),
                "cell at column {col}",
            );
            assert_eq!(ws.effective_cell_style_index(0, col).unwrap(), Some(col + 1));
            assert_eq!(ws.is_date(0, col).unwrap(), is_date);
            assert_eq!(ws.is_date_style(col + 1).unwrap(), is_date);
            let code = ws.number_format(0, col).unwrap();
            assert_eq!(code, ws.number_format_for_style(col + 1, None).unwrap());
            if id != Some(14) {
                assert_eq!(code.as_deref(), custom);
            } else {
                assert!(code.is_some());
            }
        }
        assert_eq!(ws.number_format_for_style(99, None).unwrap(), None);
        assert!(!ws.is_date_style(99).unwrap());
    };
    read(&mut wb);
    assert!(wb.to_bytes().unwrap() == input, "read-only ZIP changed");
    wb.worksheet().unwrap().cell_mut(1, 0).unwrap()
        .set_number_with_format(5.0, &Format::new().set_bold()).unwrap();
    read(&mut wb);
    let output = wb.to_bytes().unwrap();
    assert_l1_except(&input, &output, &[styles_part, "xl/worksheets/sheet1.xml"]);
    let before = m4b_xfs(&input);
    let after = m4b_xfs(&output);
    assert_eq!(&after[..before.len() - 1], &before[..before.len() - 1]);
    assert!(after[before.len() - 1].starts_with(before.last().unwrap().trim_end_matches("</cellXfs>")));
}

#[test]
fn spaced_num_fmt_id_in_date_writes_keeps_existing_date_style() {
    let input = num_fmt_id_book(
        &[Some(" 164 "), Some(" 2 ")],
        r#"<sheetData><row r="1"><c r="A1" s="1"><v>61</v></c><c r="B1" s="2"><v>62</v></c></row></sheetData>"#,
    );
    let mut wb = Workbook::from_bytes(input).unwrap();
    let mut ws = wb.worksheet().unwrap();
    let date = ExcelDateTime::from_ymd(2026, 12, 3).unwrap();
    ws.cell_mut(0, 0).unwrap().set_datetime(date).unwrap();
    ws.cell_mut(0, 1).unwrap().set_datetime(date).unwrap();
    assert_eq!(ws.effective_cell_style_index(0, 0).unwrap(), Some(1));
    assert_ne!(ws.effective_cell_style_index(0, 1).unwrap(), Some(2));
    assert_eq!(ws.number_format_parts(0, 0).unwrap(), (Some(164), Some("yyyy/m/d".to_owned())));
    assert!(ws.is_date(0, 1).unwrap());
}

#[test]
fn spaced_num_fmt_id_keeps_the_row_group_when_resetting_merge_followers() {
    let input = num_fmt_id_book(
        &[Some(" 164 "), Some("2")],
        r#"<cols><col min="2" max="2" width="9" style="2" customWidth="1"/></cols><sheetData><row r="1" s="1" customFormat="1"><c r="A1"><v>1</v></c><c r="B1" s="0"/></row></sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>"#,
    );
    let mut wb = Workbook::from_bytes(input).unwrap();
    let mut ws = wb.worksheet().unwrap();
    ws.reset_merge_follower_styles(ooxml_xlsx::CellRange::parse("A1:B1").unwrap()).unwrap();
    assert_eq!(ws.number_format_parts(0, 1).unwrap(), (Some(164), Some("yyyy/m/d".to_owned())));
}

fn num_fmt_reuse_book(entries: &[&str]) -> Vec<u8> {
    let input = num_fmt_id_book(
        &[Some("165")],
        r#"<sheetData><row r="1"><c r="A1" s="1"><v>61</v></c></row></sheetData>"#,
    );
    let xml = styles(&input);
    let old = table(&xml, "numFmts");
    let new = format!(r#"<numFmts count="{}">{}</numFmts>"#, entries.len(), entries.concat());
    p1::with_part(&input, "xl/styles.xml", &xml.replacen(old, &new, 1))
}

const DATE_164: &str = r#"<numFmt numFmtId="164" formatCode="yyyy/m/d"/>"#;
const DATE_165: &str = r#"<numFmt numFmtId="165" formatCode="yyyy/m/d"/>"#;
const DATE_166: &str = r#"<numFmt numFmtId="166" formatCode="yyyy/m/d"/>"#;
const DECIMAL_164: &str = r#"<numFmt numFmtId="164" formatCode="0.0000"/>"#;
const DECIMAL_165: &str = r#"<numFmt numFmtId="165" formatCode="0.0000"/>"#;
const CODELESS_164: &str = r#"<numFmt numFmtId="164"/>"#;
const OPAQUE_164: &str = r#"<numFmt numFmtId="164" formatCode="yyyy/m/d" xmlns:v="urn:test" v:extra="1"/>"#;
const WRAPPED_164: &str = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Fallback><numFmt numFmtId="164" formatCode="0.0000"/></mc:Fallback></mc:AlternateContent>"#;

fn write_reusing_num_fmt(wb: &mut Workbook, col: u32) -> u32 {
    let mut ws = wb.worksheet().unwrap();
    ws.cell_mut(0, col).unwrap()
        .set_number_with_format(62.0, &Format::new().set_num_format("yyyy/m/d")).unwrap();
    ws.number_format_parts(0, col).unwrap().0.unwrap()
}

#[test]
fn same_custom_num_fmt_code_reuses_its_smallest_exact_id() {
    let cases: &[&[&str]] = &[
        &[DATE_165, DATE_164],
        &[DATE_164, DATE_165],
        &[DATE_166, DATE_164, DATE_165],
        &[DATE_165, DATE_164, DATE_164],
    ];
    for entries in cases {
        let input = num_fmt_reuse_book(entries);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        assert!(wb.to_bytes().unwrap() == input, "no-edit ZIP changed");
        assert_eq!(write_reusing_num_fmt(&mut wb, 1), 164, "{entries:?}");
        assert_eq!(wb.worksheet().unwrap().number_format_parts(0, 0).unwrap().0, Some(165));
        let output = wb.to_bytes().unwrap();
        let output_styles = styles(&output);
        assert_eq!(table(&output_styles, "numFmts"), table(&styles(&input), "numFmts"));
        assert!(m4b_xfs(&output)[1].starts_with(m4b_xfs(&input)[1].trim_end_matches("</cellXfs>")));
        let mut reopened = Workbook::from_bytes(output.clone()).unwrap();
        assert_eq!(write_reusing_num_fmt(&mut reopened, 2), 164);
        assert_eq!(styles(&reopened.to_bytes().unwrap()), output_styles);
    }
}

#[test]
fn ambiguous_or_inexact_num_fmt_candidates_keep_the_existing_reuse_choice() {
    let cases: &[&[&str]] = &[
        &[DATE_165, OPAQUE_164],
        &[DATE_165, DATE_164, OPAQUE_164],
        &[DATE_165, DATE_164, DECIMAL_164],
        &[DATE_165, DECIMAL_164, DATE_164],
        &[DATE_165, CODELESS_164, DATE_164],
        &[DATE_165, DATE_164, CODELESS_164],
        &[DATE_165, DECIMAL_165, DATE_164],
        &[DATE_165, DATE_164, WRAPPED_164],
    ];
    for entries in cases {
        let input = num_fmt_reuse_book(entries);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        assert_eq!(write_reusing_num_fmt(&mut wb, 1), 165, "{entries:?}");
        assert_eq!(table(&styles(&wb.to_bytes().unwrap()), "numFmts"), table(&styles(&input), "numFmts"));
    }
}

#[test]
fn dxf_without_a_matching_dxf_code_uses_the_smallest_custom_num_fmt_id() {
    use ooxml_xlsx::DxfFormat;
    let input = num_fmt_reuse_book(&[DATE_165, DATE_164]);
    let existing = r#"<dxfs count="1"><dxf><numFmt numFmtId="166" formatCode="yyyy/m/d"/></dxf></dxfs>"#;
    for (input, want) in [
        (input.clone(), 164),
        (p1::with_part(&input, "xl/styles.xml", &styles(&input).replace(r#"<dxfs count="0"/>"#, existing)), 166),
    ] {
        let initial = styles(&input);
        let mut wb = Workbook::from_bytes(input).unwrap();
        wb.add_differential_format(&DxfFormat::new().set_num_format("yyyy/m/d")).unwrap();
        let out = styles(&wb.to_bytes().unwrap());
        assert!(table(&out, "dxfs").contains(&format!(r#"<numFmt numFmtId="{want}" formatCode="yyyy/m/d"/>"#)), "{out}");
        assert_eq!(table(&out, "numFmts"), table(&initial, "numFmts"));
    }
}
