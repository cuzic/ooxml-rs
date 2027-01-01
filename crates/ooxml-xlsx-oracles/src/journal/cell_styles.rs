//! ADR-0039 G-R1: `cell_styles` reads each cell's style per group, as written, with no `xf`
//! index; a session style reads the same before and after a save.

use std::assert_matches;

use super::fixtures::package;
use crate::journal::replay::oracle;
use super::*;
use crate::lib_journal::op::Api;
use crate::{
    Alignment, CellRange, CellStyleRead, DECLARED_FONT_NAME, DECLARED_FONT_SIZE, GroupRead, SheetRef,
};

/// `cellXfs`: 0 default; 1 a font without name/size; 2 a named style (`xfId=1`) with numFmt 14,
/// the gray fill and an alignment; 3 a font, a fill and an alignment the types cannot hold;
/// 4 a custom format; 5 a bold font with name and size.
fn styles() -> String {
    r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="0.0%"/></numFmts><fonts count="5"><font><sz val="11"/><name val="Calibri"/></font><font><b/></font><font><b/><foo/></font><font><b/><sz val="9"/><name val="Arial"/></font><font><b/><b val="0"/><outline val="0"/><shadow val="0"/><condense val="0"/><extend val="0"/><strike val="0"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor foo="1"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="9"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="1" borderId="0" xfId="1"><alignment horizontal="center" wrapText="1"/></xf><xf numFmtId="0" fontId="2" fillId="2" borderId="0" xfId="0"><alignment justifyLastLine="1"/></xf><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0" xfId="0"/><xf numFmtId="5" fontId="4" fillId="0" borderId="0" xfId="0"/><xf numFmtId="43" fontId="0" fillId="0" borderId="0" xfId="0"><alignment wrapText="0" shrinkToFit="0"/></xf><xf numFmtId="200" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="2"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Other" xfId="1"/></cellStyles><dxfs count="0"/>"#.to_owned()
}

fn base() -> Vec<u8> {
    let row = (0..9).map(|s| format!(r#"<c r="{}1" s="{s}"><v>1</v></c>"#, (b'A' + s as u8) as char)).collect::<String>() + r#"<c r="J1" s="99"><v>1</v></c>"#;
    package(&[("Sheet1", format!("<sheetData><row r=\"1\">{row}</row></sheetData>"))], &[], None, &styles())
}

fn row1(j: &mut crate::Journal, last: u32) -> Vec<Option<CellStyleRead>> {
    let r = CellRange { first: CellIndex { row: 0, col: 0 }, last: CellIndex { row: 0, col: last } };
    j.cell_styles(SheetRef::Index(0), r).unwrap()
}

#[test]
fn base_cells_are_read_per_group_as_written() {
    let mut j = crate::Journal::from_bytes(base()).unwrap();
    let all = row1(&mut j, 10);
    assert_eq!(all.len(), 11);
    assert_eq!(all[10], None, "a missing cell");
    let s = |i: usize| all[i].clone().unwrap();
    // default
    assert_eq!(s(0).num_fmt, GroupRead::Value("General".into()));
    assert_matches!(&s(0).fill, GroupRead::Value(Fill::NoFill));
    assert_eq!(s(0).alignment, GroupRead::Value(Alignment::default()));
    // a font with only `<b/>`: name and size stay absent
    let GroupRead::Value(f) = s(1).font else { panic!("font") };
    assert!(f.font.bold && f.font.name.is_empty());
    assert_eq!(f.fields & (DECLARED_FONT_NAME | DECLARED_FONT_SIZE), 0);
    // under a named style (xfId=1): its own groups as written, the named style not merged
    let named = s(2);
    assert_eq!(named.num_fmt, GroupRead::Value("mm-dd-yy".into()));
    let GroupRead::Value(f) = &named.font else { panic!("font") };
    assert_eq!(f.font.name, "Calibri");
    assert_matches!(&named.fill, GroupRead::Value(Fill::Pattern { pattern, .. }) if pattern == "gray125");
    assert_matches!(&named.alignment, GroupRead::Value(a) if a.horizontal.as_deref() == Some("center") && a.wrap);
    // not expressible groups are never defaulted
    let bad = s(3);
    assert_eq!(bad.font, GroupRead::NotExpressible);
    assert_eq!(bad.fill, GroupRead::NotExpressible);
    assert_eq!(bad.alignment, GroupRead::NotExpressible);
    assert_matches!(bad.border, GroupRead::Value(_));
    assert_eq!(s(4).num_fmt, GroupRead::Value("0.0%".into()));
    // built-in ids without a numFmts entry use openpyxl's table; an undefined custom id is not a code
    assert_eq!(s(6).num_fmt, GroupRead::Value("\"$\"#,##0_);(\"$\"#,##0)".into()));
    assert_eq!(s(7).num_fmt, GroupRead::Value(r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#.into()));
    assert_eq!(s(8).num_fmt, GroupRead::NotExpressible);
    // val="0" is False, an element without val is True, absent is None
    assert_eq!(s(1).flags.bold, Some(true));
    assert_eq!(s(1).flags.outline, None);
    assert_eq!(s(6).flags.bold, Some(false), "the last repeat wins");
    let f = s(6).flags;
    assert_eq!((f.outline, f.shadow, f.condense, f.extend, f.strike), (Some(false), Some(false), Some(false), Some(false), Some(false)));
    assert_eq!((s(7).flags.wrap_text, s(7).flags.shrink_to_fit), (Some(false), Some(false)));
    assert_eq!(s(0).flags.wrap_text, None);
    assert_eq!(named.flags.wrap_text, Some(true));
    // an `s` past cellXfs reads nothing
    let past = all[9].clone().unwrap();
    assert_eq!((&past.font, &past.fill, &past.num_fmt), (&GroupRead::NotExpressible, &GroupRead::NotExpressible, &GroupRead::NotExpressible));
    let GroupRead::Value(f) = s(5).font else { panic!("font") };
    assert_eq!((f.font.name.as_str(), f.fields), ("Arial", DECLARED_FONT_NAME | DECLARED_FONT_SIZE));
}

#[test]
fn a_session_style_reads_the_same_after_a_save_and_reopen() {
    let mut j = Journal::open(oracle()).unwrap();
    let put = |j: &mut Journal, op| j.append(Api::Native, op).unwrap();
    put(&mut j, c1("A2", CellCall::Font(italic())));
    put(&mut j, c1("A2", CellCall::Fill(red())));
    put(&mut j, c1("A2", CellCall::NumFormat("0.0".into())));
    let range = CellRange { first: at("A1"), last: at("C3") };
    let before = j.cell_styles(0, range).unwrap();
    let a2 = before[3].clone().unwrap();
    assert_eq!(a2.num_fmt, GroupRead::Value("0.0".into()));
    assert_matches!(&a2.font, GroupRead::Value(f) if f.font.italic);
    assert_matches!(&a2.fill, GroupRead::Value(Fill::Pattern { fg: Some(c), .. }) if *c == Color::rgb(0xFF0000));
    let bytes = j.save().unwrap();
    let mut j2 = Journal::open(bytes).unwrap();
    assert_eq!(j2.cell_styles(0, range).unwrap(), before);
    assert_eq!(j.cell_styles(0, range).unwrap(), before, "and the saved session itself");
}

#[test]
fn refusals_leave_the_save_byte_identical() {
    let mut j = crate::Journal::from_bytes(base()).unwrap();
    let before = j.to_bytes().unwrap();
    let r = CellRange { first: CellIndex { row: 0, col: 0 }, last: CellIndex { row: 0, col: 1 } };
    assert_matches!(j.cell_styles(SheetRef::Name("Nope"), r), Err(crate::Error::NoSuchSheet(_)));
    assert_matches!(j.cell_styles(SheetRef::Index(9), r), Err(crate::Error::NoSuchSheet(_)));
    let bad = CellRange { first: CellIndex { row: 0, col: 0 }, last: CellIndex { row: 2_000_000, col: 0 } };
    assert!(j.cell_styles(SheetRef::Index(0), bad).is_err());
    let huge = CellRange { first: CellIndex { row: 0, col: 0 }, last: CellIndex { row: 1_048_575, col: 16_383 } };
    assert_matches!(j.cell_styles(SheetRef::Index(0), huge), Err(crate::Error::RangeTooLarge { .. }));
    assert_eq!(j.to_bytes().unwrap(), before);
}

// ADR-0039 G-W5: a font with declared fields only.

fn declared(bold: bool, fields: u8) -> crate::DeclaredFont {
    let font = Font { color: None, family: None, scheme: None, name: String::new(), bold, ..Font::default() };
    let font = if fields & DECLARED_FONT_NAME != 0 { Font { name: "Arial".into(), ..font } } else { font };
    crate::DeclaredFont { font, fields }
}

/// `base()` without the dangling `s="99"` cell, which would refuse any appended style.
fn clean_base() -> Vec<u8> {
    let row = (0..9).map(|s| format!(r#"<c r="{}1" s="{s}"><v>1</v></c>"#, (b'A' + s as u8) as char)).collect::<String>();
    package(&[("Sheet1", format!("<sheetData><row r=\"1\">{row}</row></sheetData>"))], &[], None, &styles())
}

fn styles_xml(bytes: &[u8]) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name("xl/styles.xml").unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn a_declared_font_round_trips_and_writes_only_declared_fields() {
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    let cell = [CellIndex { row: 0, col: 4 }];
    for fields in [0, DECLARED_FONT_NAME, DECLARED_FONT_SIZE, DECLARED_FONT_NAME | DECLARED_FONT_SIZE] {
        let want = declared(true, fields);
        j.set_declared_font(SheetRef::Index(0), &cell, &want).unwrap();
        let read = |j: &mut crate::Journal| {
            let r = CellRange { first: cell[0], last: cell[0] };
            j.cell_styles(SheetRef::Index(0), r).unwrap()[0].clone().unwrap().font
        };
        assert_eq!(read(&mut j), GroupRead::Value(want.clone()), "fields {fields}");
        let bytes = j.to_bytes().unwrap();
        assert_eq!(read(&mut crate::Journal::from_bytes(bytes).unwrap()), GroupRead::Value(want));
    }
    // fields == 0: the new font element has neither name nor sz; the old name+size fonts are not reused
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    j.set_declared_font(SheetRef::Index(0), &cell, &declared(false, 0)).unwrap();
    let xml = styles_xml(&j.to_bytes().unwrap());
    let fonts = &xml[xml.find("<fonts").unwrap()..xml.find("</fonts>").unwrap()];
    assert!(fonts.starts_with(r#"<fonts count="6">"#) && fonts.ends_with("<font/>"), "{fonts}");
    // a declared bold font reuses the existing `<font><b/></font>` (fontId 1), not an Arial 9 bold one
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    j.set_declared_font(SheetRef::Index(0), &cell, &declared(true, 0)).unwrap();
    let xml = styles_xml(&j.to_bytes().unwrap());
    assert!(xml.contains(r#"<fonts count="5""#), "reused: {xml}");
}

#[test]
fn declared_font_refusals_leave_the_save_byte_identical() {
    let mut j = crate::Journal::from_bytes(base()).unwrap();
    let before = j.to_bytes().unwrap();
    let f = declared(true, 0);
    assert_matches!(j.set_declared_font(SheetRef::Name("Nope"), &[CellIndex { row: 0, col: 0 }], &f), Err(crate::Error::NoSuchSheet(_)));
    // all or none: J1 has `s="99"` past cellXfs, which refuses the whole list
    let cells = [CellIndex { row: 0, col: 0 }, CellIndex { row: 0, col: 9 }];
    assert!(j.set_declared_font(SheetRef::Index(0), &cells, &f).is_err());
    assert_eq!(j.to_bytes().unwrap(), before);
}

/// ADR-0039 M2 S-R: `default_cell_style` is `cellXfs[0]` as `cell_styles` reads a cell with `s=0`.
#[test]
fn default_cell_style_is_the_first_xf() {
    let mut j = crate::Journal::from_bytes(base()).unwrap();
    let first = row1(&mut j, 0).remove(0).unwrap();
    assert_eq!(j.default_cell_style(SheetRef::Index(0)).unwrap(), first);
    let second = row1(&mut j, 1).remove(1).unwrap();
    assert_ne!(j.default_cell_style(SheetRef::Index(0)).unwrap(), second, "cellXfs[1] has another font");
}

// ADR-0039 M2 C: theme, indexed and auto colours, and the Excel-made font fields, are written and read back as given.
#[test]
fn theme_indexed_and_auto_colours_and_excel_font_fields_round_trip() {
    use crate::{Border, Color, Side, Tint, VertAlign};
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    let at = |c| [CellIndex { row: 0, col: c }];
    let theme = Color::Theme { index: 1, tint: Tint::new(0.4).unwrap() };
    let font = Font {
        color: Some(theme), family: Some(2), scheme: Some("minor".into()), charset: Some(128), vert_align: Some(VertAlign::Superscript),
        condense: true, extend: true, name: "Arial".into(), ..Font::default()
    };
    let want = crate::DeclaredFont { font, fields: DECLARED_FONT_NAME | crate::DECLARED_FONT_CONDENSE | crate::DECLARED_FONT_EXTEND };
    j.set_declared_font(SheetRef::Index(0), &at(0), &want).unwrap();
    let fill = Fill::Pattern { pattern: "solid".into(), fg: Some(Color::Indexed(10)), bg: Some(Color::Auto) };
    j.set_fill(SheetRef::Index(0), &at(1), &fill).unwrap();
    let side = |color| Some(Side { style: "thin".into(), color: Some(color) });
    let border = Border { left: side(theme), right: side(Color::Indexed(9)), top: side(Color::Auto), ..Border::default() };
    j.set_border(SheetRef::Index(0), &at(2), &border).unwrap();
    let read = |j: &mut crate::Journal| row1(j, 2);
    let check = |rows: Vec<Option<CellStyleRead>>| {
        assert_eq!(rows[0].clone().unwrap().font, GroupRead::Value(want.clone()));
        assert_eq!(rows[1].clone().unwrap().fill, GroupRead::Value(fill.clone()));
        let GroupRead::Value(b) = rows[2].clone().unwrap().border else { panic!("border") };
        assert_eq!((b.left, b.right, b.top), (border.left.clone(), border.right.clone(), border.top.clone()));
    };
    check(read(&mut j));
    check(read(&mut crate::Journal::from_bytes(j.to_bytes().unwrap()).unwrap()));
}

// ADR-0039 u11: a declared `strike`/`condense`/`extend` bit with a false value is written as `val="0"` and read back.
#[test]
fn declared_font_false_flags_are_written_as_val_zero() {
    use crate::{DECLARED_FONT_CONDENSE, DECLARED_FONT_EXTEND, DECLARED_FONT_STRIKE};
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    let at = |c| [CellIndex { row: 0, col: c }];
    let all = DECLARED_FONT_STRIKE | DECLARED_FONT_CONDENSE | DECLARED_FONT_EXTEND;
    let off = crate::DeclaredFont { font: Font::default(), fields: all };
    let mixed = crate::DeclaredFont { font: Font { strike: true, ..Font::default() }, fields: all };
    j.set_declared_font(SheetRef::Index(0), &at(0), &off).unwrap();
    j.set_declared_font(SheetRef::Index(0), &at(1), &mixed).unwrap();
    let bytes = j.to_bytes().unwrap();
    let styles = styles_xml(&bytes);
    assert!(styles.contains(r#"<font><strike val="0"/><condense val="0"/><extend val="0"/>"#), "{styles}");
    assert!(styles.contains(r#"<font><strike/><condense val="0"/><extend val="0"/>"#));
    let rows = row1(&mut crate::Journal::from_bytes(bytes).unwrap(), 1);
    let font = |i: usize| match rows[i].clone().unwrap().font { GroupRead::Value(f) => f, other => panic!("{other:?}") };
    assert_eq!((font(0).font.strike, font(0).fields & all), (false, all));
    assert_eq!((font(1).font.strike, font(1).fields & all), (true, all));
    // without the bit nothing is written for a false flag
    let plain = crate::DeclaredFont { font: Font::default(), fields: 0 };
    let mut k = crate::Journal::from_bytes(clean_base()).unwrap();
    k.set_declared_font(SheetRef::Index(0), &at(0), &plain).unwrap();
    let before = styles_xml(&clean_base()).matches(r#"val="0""#).count();
    assert_eq!(styles_xml(&k.to_bytes().unwrap()).matches(r#"val="0""#).count(), before);
}

// ADR-0039 P: the protection group is written alone, read back per group, and a refusal changes nothing.
#[test]
fn protection_round_trips_keeps_other_groups_and_refuses_unchanged() {
    use crate::Protection;
    let mut j = crate::Journal::from_bytes(clean_base()).unwrap();
    let at = |c| [CellIndex { row: 0, col: c }];
    let read = |j: &mut crate::Journal| row1(j, 2);
    assert!(read(&mut j).iter().all(|r| r.as_ref().unwrap().protection == GroupRead::Value(Protection::default())));
    let want = Protection { locked: false, hidden: true };
    j.set_protection(SheetRef::Index(0), &at(2), want).unwrap(); // xf 2: numFmt 14, a fill, an alignment
    let check = |rows: Vec<Option<CellStyleRead>>| {
        let (before, after) = (rows[1].clone().unwrap(), rows[2].clone().unwrap());
        assert_eq!(after.protection, GroupRead::Value(want));
        assert_eq!(before.protection, GroupRead::Value(Protection::default()));
        assert_eq!(after.num_fmt, GroupRead::Value("mm-dd-yy".into()));
        assert_matches!(after.alignment, GroupRead::Value(Alignment { horizontal: Some(_), wrap: true, .. }));
    };
    check(read(&mut j));
    check(read(&mut crate::Journal::from_bytes(j.to_bytes().unwrap()).unwrap()));
    // Err => byte-identical: J1 has `s="99"` past cellXfs, which refuses the whole list
    let mut j = crate::Journal::from_bytes(base()).unwrap();
    let before = j.to_bytes().unwrap();
    let cells = [CellIndex { row: 0, col: 0 }, CellIndex { row: 0, col: 9 }];
    assert!(j.set_protection(SheetRef::Index(0), &cells, want).is_err());
    assert_matches!(j.set_protection(SheetRef::Name("Nope"), &cells[..1], want), Err(crate::Error::NoSuchSheet(_)));
    assert_eq!(j.to_bytes().unwrap(), before);
}
