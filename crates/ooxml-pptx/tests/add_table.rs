//! Table creation (G2): `SlideMut::add_table` on an existing deck and on
//! `Presentation::new()`. A 3×4 table takes cell text, `merge`, `set_border`,
//! `set_fill`, `set_column_width` and `set_style`, and reads back through the
//! table read API; the width/height remainder lands on the last column and
//! row; refusals are byte-identical; untouched parts keep their bytes.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use ooxml_pptx::{
    CellFill, ColorSpec, ColorTransform, Edge, Error, Line, Presentation, Rect, SchemeColor,
    ShapeKind, Side, SlideMut, TableColor, WriteColor,
};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";
const TABLE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

const RECT: Rect = Rect { x: 1_000, y: 2_000, cx: 400_000, cy: 300_000 };
const STYLE: &str = "{073a0daa-6af3-43ab-8588-cec1d06c72b9}";
const STYLE_CANON: &str = "{073A0DAA-6AF3-43AB-8588-CEC1D06C72B9}";

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}/{rel}")).unwrap()
}

/// `name -> (compression method, crc32, compressed bytes)`.
type RawEntry = (zip::CompressionMethod, u32, Vec<u8>);

fn raw_entries(b: &[u8]) -> BTreeMap<String, RawEntry> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index_raw(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        out.insert(f.name().unwrap().into_owned(), (f.compression(), f.crc32(), v));
    }
    out
}

fn part(b: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// Rewrites one entry in a package.
fn patch(b: &[u8], name: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let n = e.name().unwrap().into_owned();
        let mut s = Vec::new();
        e.read_to_end(&mut s).unwrap();
        if n == name {
            s = f(String::from_utf8(s).unwrap()).into_bytes();
        }
        w.start_file(n, opts).unwrap();
        w.write_all(&s).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// The output of an untouched open → save, the reference for "nothing changed".
fn unchanged(b: &[u8]) -> Vec<u8> {
    Presentation::from_bytes(b.to_vec()).unwrap().to_bytes().unwrap()
}

/// The last `<p:graphicFrame>` block of a slide part: the created table sits
/// at the end of `p:spTree`.
fn last_frame(xml: &str) -> &str {
    let start = xml.rfind("<p:graphicFrame>").expect("a graphicFrame");
    let end = start + xml[start..].find("</p:graphicFrame>").unwrap() + "</p:graphicFrame>".len();
    &xml[start..end]
}

fn widths(frame: &str) -> Vec<i64> {
    frame
        .split("<a:gridCol")
        .skip(1)
        .map(|s| s.split("w=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap())
        .collect()
}

fn heights(frame: &str) -> Vec<i64> {
    frame
        .split("<a:tr h=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().parse().unwrap())
        .collect()
}

/// Creates a 3×4 table and edits it through the existing `TableMut` and
/// cell APIs.
fn populate(slide: &mut SlideMut<'_>) {
    let mut shape = slide.add_table(RECT, 3, 4).unwrap();
    shape.table_mut().unwrap().check().unwrap();
    for (r, c, text) in [(0, 0, "A"), (0, 1, "B"), (1, 0, "C"), (1, 1, "D"), (2, 3, "corner")] {
        shape.table_cell_mut(r, c).unwrap().set_text(text).unwrap();
    }
    let mut t = shape.table_mut().unwrap();
    t.merge(0, 0, 1, 1).unwrap();
    t.set_border(0, 0, Edge::Left, &Line::Solid { width: 12_700, color: TableColor::Rgb([255, 0, 0]) })
        .unwrap();
    t.set_fill(2, 3, &CellFill::Solid(TableColor::Scheme("accent1".into()))).unwrap();
    t.set_column_width(3, 150_000).unwrap();
    t.set_style(Some(STYLE)).unwrap();
}

fn check_frame(frame: &str, id: u32) {
    for expected in [
        format!("id=\"{id}\""),
        format!("name=\"Table {}\"", id - 1),
        "<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr>".into(),
        "<p:nvPr/>".into(),
        "<a:off x=\"1000\" y=\"2000\"/><a:ext cx=\"450000\" cy=\"300000\"/>".into(),
        format!("uri=\"{TABLE_URI}\""),
        format!("<a:tableStyleId>{STYLE_CANON}</a:tableStyleId>"),
    ] {
        assert!(frame.contains(&expected), "{expected}\n{frame}");
    }
    assert_eq!(widths(frame), [100_000, 100_000, 100_000, 150_000]);
    assert_eq!(heights(frame), [100_000, 100_000, 100_000]);
    assert_eq!(frame.matches("<a:tcPr").count(), 12);
    assert_eq!(frame.matches("<a:txBody>").count(), 12);
    assert!(frame.contains("gridSpan=\"2\""), "{frame}");
    assert!(frame.contains("rowSpan=\"2\""), "{frame}");
}

fn check_reloaded(deck: &mut Presentation, index: usize, expect_id: u32) {
    let slide = deck.slide(index).unwrap();
    let shapes = slide.shapes();
    let shape = shapes.iter().find(|s| s.id().unwrap() == expect_id).expect("the new table");
    assert_eq!(*shape.kind(), ShapeKind::Table);
    assert_eq!(shape.name().unwrap(), format!("Table {}", expect_id - 1));
    let table = shape.table().unwrap();
    let rows = table.rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].len(), 4);
    let cell = |r: usize, c: usize| table.cell(r, c).unwrap();
    assert_eq!(cell(0, 0).text_body().unwrap().text(), "A\nB\nC\nD");
    assert_eq!(cell(0, 0).grid_span().unwrap(), 2);
    assert_eq!(cell(0, 0).row_span().unwrap(), 2);
    for (r, c) in [(0, 1), (1, 0), (1, 1)] {
        assert!(cell(r, c).is_merged().unwrap(), "({r}, {c})");
        assert_eq!(cell(r, c).text_body().unwrap().text(), "");
    }
    assert!(!cell(2, 3).is_merged().unwrap());
    assert_eq!(cell(2, 3).text_body().unwrap().text(), "corner");
}

#[test]
fn add_table_to_an_existing_deck_and_edit() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let first_id = deck.next_shape_id(0).unwrap();
    {
        let mut slide = deck.slide_mut(0).unwrap();
        populate(&mut slide);
    }
    let output = deck.to_bytes().unwrap();

    check_frame(last_frame(&part(&output, FIRST_SLIDE)), first_id);
    check_reloaded(&mut Presentation::from_bytes(output).unwrap(), 0, first_id);
}

#[test]
fn add_table_to_a_new_deck() {
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    assert_eq!(blank.name.as_deref(), Some("Blank"));
    {
        let mut slide = deck.add_slide(&blank, None).unwrap();
        populate(&mut slide);
    }
    let output = deck.to_bytes().unwrap();

    // the only shape after the group: id 2, named like the fixture's.
    check_frame(last_frame(&part(&output, FIRST_SLIDE)), 2);
    check_reloaded(&mut Presentation::from_bytes(output).unwrap(), 0, 2);
}

#[test]
fn remainder_goes_to_the_last_column_and_row() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.add_table(Rect { x: 0, y: 0, cx: 10, cy: 10 }, 3, 4).unwrap();
    shape.table_mut().unwrap().check().unwrap();
    drop(slide);
    let frame = last_frame(&part(&deck.to_bytes().unwrap(), FIRST_SLIDE)).to_owned();
    assert_eq!(widths(&frame), [2, 2, 2, 4]);
    assert_eq!(heights(&frame), [3, 3, 4]);
    assert_eq!(widths(&frame).iter().sum::<i64>(), 10);
    assert_eq!(heights(&frame).iter().sum::<i64>(), 10);

    // the boundary: exactly 1 EMU per column and row still succeeds.
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.add_table(Rect { x: 0, y: 0, cx: 4, cy: 3 }, 3, 4).unwrap();
    shape.table_mut().unwrap().check().unwrap();
    drop(slide);
    let frame = last_frame(&part(&deck.to_bytes().unwrap(), FIRST_SLIDE)).to_owned();
    assert_eq!(widths(&frame), [1, 1, 1, 1]);
    assert_eq!(heights(&frame), [1, 1, 1]);
}

#[test]
fn refusals_leave_the_package_byte_identical() {
    let input = fixture("poi/sample.pptx");
    // 0 rows, 0 columns, over the 1000 limit.
    for (rows, cols) in [(0, 4), (3, 0), (1001, 4), (3, 1001)] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_table(RECT, rows, cols).map(|_| ()),
            Err(Error::ValueOutOfRange { .. }),
            "{rows}x{cols}"
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
    // the rectangle is too small: a column or row would be 0 EMU.
    for rect in [Rect { cx: 3, ..RECT }, Rect { cy: 2, ..RECT }] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_table(rect, 3, 4).map(|_| ()),
            Err(Error::ValueOutOfRange { .. }),
            "{rect:?}"
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
    // invalid rectangles are refused by the shared bounds.
    for rect in [Rect { cx: -1, ..RECT }, Rect { cy: -1, ..RECT }] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_table(rect, 3, 4).map(|_| ()),
            Err(Error::ValueOutOfRange { .. }),
            "{rect:?}"
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
}

#[test]
fn added_table_keeps_other_parts_byte_identical() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().add_table(RECT, 3, 4).unwrap();
    let output = deck.to_bytes().unwrap();

    // no new parts, relationships or content types: only the slide changes.
    let mut before = raw_entries(&input);
    let mut after = raw_entries(&output);
    before.remove(FIRST_SLIDE).unwrap();
    after.remove(FIRST_SLIDE).unwrap();
    assert_eq!(before, after);
}

#[test]
fn trailing_alternate_content_with_a_shape_refuses_and_stays_identical() {
    // The Fallback holds a p:pic and an extLst, so the ranked append would
    // place the new frame before the AC, leaving that shape above it
    // (same patch as the picture z-order test).
    let input = patch(&fixture("open-xml-sdk/Of16-01.pptx"), FIRST_SLIDE, |xml| {
        xml.replace(
            "</mc:Fallback></mc:AlternateContent></p:spTree>",
            "<p:extLst/></mc:Fallback></mc:AlternateContent></p:spTree>",
        )
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let result = deck.slide_mut(0).unwrap().add_table(RECT, 3, 4).map(|_| ());
    assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
}

#[test]
fn fresh_table_takes_row_and_column_inserts_and_deletes() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    {
        let mut shape = slide.add_table(RECT, 2, 3).unwrap();
        shape.table_cell_mut(0, 0).unwrap().set_text("stay").unwrap();
        let mut t = shape.table_mut().unwrap();
        t.check().unwrap();
        t.insert_row(1).unwrap();
        t.insert_column(2).unwrap();
        assert_eq!(t.size(), (3, 4));
        t.check().unwrap();
        // remove the inserted row and column again: the marker survives.
        t.delete_row(1).unwrap();
        t.delete_column(2).unwrap();
        assert_eq!(t.size(), (2, 3));
        t.check().unwrap();
    }
    let id = slide.as_slide().shapes().last().unwrap().id().unwrap();
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let mut reopened = Presentation::from_bytes(output).unwrap();
    let mut slide = reopened.slide_mut(0).unwrap();
    assert_eq!(*slide.as_slide().shapes().last().unwrap().kind(), ShapeKind::Table);
    let mut shape = slide.shape_mut_by_id(id).unwrap();
    let t = shape.table_mut().unwrap();
    assert_eq!(t.size(), (2, 3));
    t.check().unwrap();
    drop(slide);
    let slide = reopened.slide(0).unwrap();
    let table = slide.shapes().iter().find(|s| s.id().unwrap() == id).unwrap().table().unwrap();
    assert_eq!(table.cell(0, 0).unwrap().text_body().unwrap().text(), "stay");
}

/// Adds a 2x2 table to the sample deck, applies `f` to it and saves.
fn with_table(f: impl FnOnce(&mut ooxml_pptx::TableMut<'_>)) -> Vec<u8> {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    {
        let mut slide = deck.slide_mut(0).unwrap();
        let mut shape = slide.add_table(RECT, 2, 2).unwrap();
        f(&mut shape.table_mut().unwrap());
    }
    deck.to_bytes().unwrap()
}

#[test]
fn set_solid_fill_writes_transforms_and_refuses_unchanged() {
    let ok = ColorSpec {
        color: WriteColor::Rgb([1, 2, 3]),
        transforms: vec![ColorTransform::Alpha(40_000)],
    };
    let xml = part(&with_table(|t| t.set_solid_fill(0, 1, &ok).unwrap()), FIRST_SLIDE);
    assert!(xml.contains(r#"<a:solidFill><a:srgbClr val="010203"><a:alpha val="40000"/>"#), "{xml}");

    // refusals (placeholder scheme colour, missing cell) leave the bytes unchanged.
    let bad = ColorSpec { color: WriteColor::Scheme(SchemeColor::PhColor), transforms: vec![] };
    let baseline = with_table(|_| {});
    let refused = with_table(|t| {
        assert_matches!(t.set_solid_fill(0, 0, &bad), Err(Error::InvalidSchemeColor));
        assert_matches!(t.set_solid_fill(5, 0, &ok), Err(Error::CellNotFound { .. }));
    });
    assert_eq!(refused, baseline);
}

/// ADR-0013 note "set_solid_fill" (PR #1007 m1): only the fill of `a:tcPr` changes; its
/// margins and borders keep their bytes, exactly as `set_fill` of the same colour writes them.
#[test]
fn set_solid_fill_keeps_the_other_tcpr_children() {
    let setup = |t: &mut ooxml_pptx::TableMut<'_>, fill: [u8; 3]| {
        t.set_margin(0, 1, Side::Left, Some(12_700)).unwrap();
        let line = Line::Solid { width: 12_700, color: TableColor::Rgb([255, 0, 0]) };
        t.set_cell_edge(0, 1, Edge::Left, &line).unwrap();
        t.set_cell_edge(0, 1, Edge::Bottom, &line).unwrap();
        t.set_fill(0, 1, &CellFill::Solid(TableColor::Rgb(fill))).unwrap();
    };
    let expected = part(&with_table(|t| setup(t, [1, 2, 3])), FIRST_SLIDE);
    let spec = ColorSpec { color: WriteColor::Rgb([1, 2, 3]), transforms: vec![] };
    let replaced = part(
        &with_table(|t| {
            setup(t, [9, 9, 9]);
            t.set_solid_fill(0, 1, &spec).unwrap();
        }),
        FIRST_SLIDE,
    );
    assert!(expected.contains(r#"marL="12700""#) && expected.contains("<a:lnB "), "{expected}");
    assert_eq!(replaced, expected);
}

#[test]
fn sys_dash_border_writes_prst_dash() {
    let line = Line::SysDash { width: 12_700, color: TableColor::Rgb([255, 0, 0]) };
    let xml = part(&with_table(|t| t.set_border(0, 0, Edge::Left, &line).unwrap()), FIRST_SLIDE);
    assert!(xml.contains(r#"<a:prstDash val="sysDash"/>"#), "{xml}");
    let bad = Line::SysDash { width: 20_116_801, color: TableColor::Rgb([255, 0, 0]) };
    let refused = with_table(|t| {
        assert_matches!(t.set_border(0, 0, Edge::Left, &bad), Err(Error::ValueOutOfRange { .. }));
    });
    assert_eq!(refused, with_table(|_| {}));
}
