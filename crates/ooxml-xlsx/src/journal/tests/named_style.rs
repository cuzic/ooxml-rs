//! ADR-0039 N: `add_named_style` as a workbook-scoped barrier op (ADR-0024 post-acceptance note
//! "Three ops for ADR-0039 M2", part b): the fixed cases of the registry changes (session
//! `cellStyleXfs` entries are roots, the Base-node return is vetoed), the refusals (`Err` =>
//! byte-identical), replay and truncation (undo is by replay), and the reads.

use super::barrier::{barrier, refuse};
use super::commit::run_ops;
use super::fixtures::{custom_styles, package};
use super::*;
use crate::journal::op::BarrierCall;
use crate::{DeclaredFont, NamedStyleSpec, NumFormat};

const SHEET: &str = r#"<dimension ref="A1:C3"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData>"#;

fn spec(name: &str) -> NamedStyleSpec {
    NamedStyleSpec {
        name: name.into(),
        builtin_id: None,
        hidden: false,
        num_format: None,
        font: None,
        fill: None,
        border: None,
        alignment: None,
        protection: None,
    }
}

fn blank() -> crate::Font {
    crate::Font { color: None, family: None, scheme: None, name: String::new(), ..crate::Font::default() }
}

fn bold_style(name: &str) -> NamedStyleSpec {
    NamedStyleSpec { font: Some(DeclaredFont { font: crate::Font { bold: true, ..blank() }, fields: 0 }), ..spec(name) }
}

fn italic_style(name: &str) -> NamedStyleSpec {
    NamedStyleSpec { font: Some(DeclaredFont { font: crate::Font { italic: true, ..blank() }, fields: 0 }), ..spec(name) }
}

fn add(s: NamedStyleSpec) -> OpInput {
    barrier(0, None, BarrierCall::AddNamedStyle(s))
}

fn named(a1: &str, name: &str) -> OpInput {
    c1(a1, CellCall::NamedStyle(name.into()))
}

fn base_with(styles: &str) -> Vec<u8> {
    package(&[("Sheet1", SHEET.to_owned())], &[], None, styles)
}

fn base() -> Vec<u8> {
    base_with(&custom_styles(false))
}

fn styles_of(bytes: &[u8]) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part("xl/styles.xml").unwrap().to_vec()).unwrap()
}

/// Oracle 1 (the pre-save assertions) and the live save of `ops`.
fn saved(base: &[u8], ops: &[OpInput]) -> Vec<u8> {
    run(base, ops.to_vec()).finish_live();
    let mut j = Journal::open(base.to_vec()).unwrap();
    run_ops(&mut j, ops);
    j.save().unwrap()
}

/// The `<font>` elements of `fonts`, in order.
fn fonts(styles: &str) -> Vec<String> {
    let body = &styles[styles.find("<fonts").unwrap()..styles.find("</fonts>").unwrap()];
    body.split("<font>").skip(1).map(str::to_owned).collect()
}

#[test]
fn n01_add_apply_save_and_replay() {
    let mut p = Pair::new(&base());
    p.step(add(NamedStyleSpec { fill: Some(red()), num_format: Some(NumFormat::Code("0.000".into())), ..bold_style("Gen0") })).unwrap();
    p.step(named("A1", "Gen0")).unwrap();
    p.finish();
    super::barrier::assert_replays(&mut p);
    let out = saved(&base(), &[add(NamedStyleSpec { fill: Some(red()), ..bold_style("Gen0") }), named("A1", "Gen0")]);
    let s = styles_of(&out);
    assert!(s.contains(r#"<cellStyleXfs count="2">"#), "{s}");
    assert!(s.contains(r#"<cellStyles count="2">"#), "{s}");
    assert!(s.contains(r#"<cellStyle name="Gen0" xfId="1"/>"#), "{s}");
    assert!(s.contains(r#"applyFont="1""#) && s.contains("<b/>"), "{s}");
}

#[test]
fn n02_refusals_leave_the_bytes_alone() {
    let mut p = Pair::new(&base());
    p.step(add(bold_style("Gen0"))).unwrap();
    for op in [add(bold_style("Gen0")), add(bold_style("gen0")), add(bold_style("NORMAL")), add(spec("")), named("A1", "Nope")] {
        refuse(&mut p, op);
    }
    p.step(add(italic_style("Gen1"))).unwrap();
    p.finish();
}

#[test]
fn n03_a_missing_or_empty_table_refuses() {
    let styles = custom_styles(false);
    let empty_csx = styles.replace(r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#, r#"<cellStyleXfs count="0"/>"#);
    let no_cs = styles.replace(r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#, "");
    let empty_cs = styles.replace(r#"<cellStyle name="Normal" xfId="0" builtinId="0"/>"#, "").replace(r#"<cellStyles count="1">"#, r#"<cellStyles count="0">"#);
    let no_csx = styles.replace(r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#, "");
    let ac = styles.replace(
        r#"<cellStyles count="1">"#,
        r#"<cellStyles count="1"><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x"/></mc:AlternateContent>"#,
    );
    for (what, s) in [
        ("empty cellStyleXfs", empty_csx),
        ("no cellStyleXfs", no_csx),
        ("no cellStyles", no_cs),
        ("empty cellStyles", empty_cs),
        ("cellStyles with mc:AlternateContent", ac),
    ] {
        assert_ne!(s, styles, "{what}: the replacement matched");
        let mut p = Pair::new(&base_with(&s));
        assert!(matches!(refuse(&mut p, add(bold_style("Gen0"))), Error::NotExpressible(_)), "{what}");
    }
}

/// A Base `xfId` past `cellStyleXfs` (the file's own dangling reference): the add is refused.
#[test]
fn n03b_a_dangling_base_xf_id_refuses() {
    let styles = custom_styles(false).replace(r#"borderId="0" xfId="0" applyNumberFormat="1""#, r#"borderId="0" xfId="3" applyNumberFormat="1""#);
    assert_ne!(styles, custom_styles(false), "the replacement matched");
    let mut p = Pair::new(&base_with(&styles));
    assert!(matches!(refuse(&mut p, add(bold_style("Gen0"))), Error::DanglingReference { .. }));
}

/// A name XML cannot carry is refused.
#[test]
fn n03c_an_xml_invalid_name_refuses() {
    let mut p = Pair::new(&base());
    refuse(&mut p, add(bold_style("a\u{1}b")));
}

/// `cellXfs` + `cellStyleXfs` exactly at the limit: one more entry is refused.
#[test]
fn n03d_the_combined_table_limit_refuses() {
    let xfs = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#.repeat(65_489);
    let styles = custom_styles(false);
    let from = styles.find("<cellXfs").unwrap();
    let to = styles.find("</cellXfs>").unwrap();
    let full = format!(r#"{}<cellXfs count="65489">{xfs}{}"#, &styles[..from], &styles[to..]);
    let mut p = Pair::new(&base_with(&full));
    assert!(matches!(refuse(&mut p, add(spec("Gen0"))), Error::StyleTableFull { .. }));
}

/// Two saves: a session entry becomes a Base entry after the first, so the second save counts it as
/// Base (`base_style_counts` reads `cellStyleXfs` again) and its font does not move.
#[test]
fn n10_a_session_entry_is_base_after_a_save() {
    let mut j = Journal::open(base()).unwrap();
    run_ops(&mut j, &[add(bold_style("Gen0"))]);
    let first = j.save().unwrap();
    let s = styles_of(&first);
    assert!(s.contains(r#"<cellStyleXfs count="2">"#) && fonts(&s).len() == 3, "{s}");
    run_ops(&mut j, &[add(italic_style("Gen1")), named("A1", "Gen1"), named("B1", "Gen0")]);
    let second = j.save().unwrap();
    let s = styles_of(&second);
    let f = fonts(&s);
    assert!(f.len() == 4 && f[2].contains("<b/>") && f[3].contains("<i/>"), "Gen0's font stays, Gen1's is appended: {s}");
    assert!(s.contains(r#"<cellStyleXfs count="3">"#) && s.contains(r#"fontId="2""#) && s.contains(r#"fontId="3""#), "{s}");
    assert_eq!(j.save().unwrap(), second, "an empty save is the same bytes");
    run_ops(&mut j, &[c1("A1", CellCall::StyleIndex(0))]);
    let third = j.save().unwrap();
    let s = styles_of(&third);
    assert!(s.contains(r#"<cellStyle name="Gen1" xfId="2"/>"#) && fonts(&s).len() == 4, "{s}");
    assert_eq!(j.with_sheet(0, |w| w.cell_style_name(at("B1").row, at("B1").col)).unwrap().as_deref(), Some("Gen0"));
}

/// Fixed case 1: add and save without use. The entry, its font and the counts survive.
#[test]
fn n04_an_unused_session_entry_survives_the_save() {
    let out = saved(&base(), &[add(bold_style("Gen0"))]);
    let s = styles_of(&out);
    assert!(s.contains(r#"<cellStyle name="Gen0" xfId="1"/>"#), "no veto: {s}");
    assert_eq!(fonts(&s).len(), 3, "not a root: the style's font is kept: {s}");
    assert!(s.contains(r#"<cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" applyFont="1"/></cellStyleXfs>"#), "{s}");
}

/// The veto of the Base-node return: an entry with no font, fill or border of its own still keeps the
/// styles part out of the Base's node.
#[test]
fn n04b_an_entry_with_no_session_item_vetoes_the_base_node_return() {
    let out = saved(&base(), &[add(spec("Plain"))]);
    let s = styles_of(&out);
    assert!(s.contains(r#"<cellStyle name="Plain" xfId="1"/>"#) && s.contains(r#"<cellStyleXfs count="2">"#), "{s}");
}

/// Fixed case 2: two session fonts used in the reverse of their add order. The entries' own
/// fonts come first, in table order, so the numbering is the add order.
#[test]
fn n05_roots_are_walked_before_the_sheets_references() {
    let ops = [add(italic_style("Gen0")), add(bold_style("Gen1")), named("A1", "Gen1"), named("B1", "Gen0")];
    let out = saved(&base(), &ops);
    let s = styles_of(&out);
    let f = fonts(&s);
    assert_eq!(f.len(), 4, "{s}");
    assert!(f[2].contains("<i/>") && f[3].contains("<b/>"), "fonts in the add order: {s}");
    assert!(s.contains(r#"<xf numFmtId="0" fontId="2" fillId="0" borderId="0" applyFont="1"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0" applyFont="1"/></cellStyleXfs>"#), "{s}");
}

/// Fixed case 3: apply, then restyle the cell away, then save. The cell format is dropped, the
/// named style stays.
#[test]
fn n06_restyled_away_leaves_the_named_style() {
    let ops = [add(bold_style("Gen0")), named("A1", "Gen0"), c1("A1", CellCall::StyleIndex(0))];
    let out = saved(&base(), &ops);
    let s = styles_of(&out);
    assert!(s.contains(r#"<cellStyle name="Gen0" xfId="1"/>"#), "{s}");
    assert_eq!(fonts(&s).len(), 3, "{s}");
    assert!(s.contains(r#"<cellXfs count="4">"#), "the cell's xf is dropped: {s}");
}

/// Undo is by replay: cutting the add leaves the Base's styles part, byte for byte.
#[test]
fn n07_truncating_the_add_restores_the_base_styles() {
    let base = base();
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &[num("C3", 1.0), add(bold_style("Gen0")), named("A1", "Gen0")]);
    let cut = j.log()[0].seq; // truncate keeps ops up to and including `seq`
    j.truncate(cut).unwrap();
    assert_eq!(j.with_workbook(|w| w.named_style_names()).unwrap(), vec!["Normal".to_owned()]);
    let out = j.save().unwrap();
    assert_eq!(styles_of(&out), styles_of(&base));
}

#[test]
fn n08_reads() {
    let mut j = Journal::open(base()).unwrap();
    run_ops(&mut j, &[add(bold_style("Gen0")), named("A1", "Gen0")]);
    assert_eq!(j.with_workbook(|w| w.named_style_names()).unwrap(), ["Normal", "Gen0"]);
    let name = |j: &mut Journal, a1: &str| j.with_sheet(0, |w| w.cell_style_name(at(a1).row, at(a1).col)).unwrap();
    assert_eq!(name(&mut j, "A1").as_deref(), Some("Gen0"));
    assert_eq!(name(&mut j, "B1").as_deref(), Some("Normal"));
    assert_eq!(name(&mut j, "C3").as_deref(), Some("Normal"), "a cell with no element reads cellXfs[0]");
}

/// A content-form `xf` naming a session `cellStyleXfs` entry that does not exist (yet) is refused.
#[test]
fn n09_a_content_xf_with_a_session_xf_id_must_exist() {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    let counts = wb.base_style_counts().unwrap();
    assert_eq!((counts.cell_style_xfs, counts.cell_styles), (1, 1));
    let content = |xf_id: &str| crate::registry::styles::XfContent {
        attrs: vec![("xfId".into(), xf_id.into())],
        num_fmt: crate::registry::styles::NumFmtRef::Id(0),
        font: crate::registry::styles::Part::Base(0),
        fill: crate::registry::styles::Part::Base(0),
        border: crate::registry::styles::Part::Base(0),
        alignment: None,
        protection: None,
    };
    let at = CellIndex::parse("C3").unwrap();
    // no session entry yet: an `xfId` is carried as it is (and a later add refuses to give it a meaning)
    wb.set_cell_xf(0, at, &content("0"), &counts).unwrap();
    wb.add_named_style(&bold_style("Gen0")).unwrap();
    let e = wb.set_cell_xf(0, at, &content("2"), &counts).expect_err("entry 2 is not there");
    assert!(matches!(e, Error::DanglingReference { .. }), "{e:?}");
    wb.set_cell_xf(0, at, &content("1"), &counts).unwrap();
}
