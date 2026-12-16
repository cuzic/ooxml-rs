//! ADR-0018 L44: standard two-cell anchors follow the edited grid.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_core::{Package, PartNameRequest, QName, Target, XmlDocument};
use ooxml_xlsx::{Error, Workbook};

const DATA: &str = "xl/worksheets/sheet1.xml";
const OTHER: &str = "xl/worksheets/sheet2.xml";
const DRAWING: &str = "xl/drawings/drawing1.xml";
const OTHER_DRAWING: &str = "xl/drawings/drawing2.xml";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const CT: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

// Marker order is column, column offset, row, row offset.
const FROM: [u32; 4] = [2, 21, 1, 22];
const TO: [u32; 4] = [6, 61, 5, 62];

fn anchor(mode: &str, id: u32, from: [u32; 4], to: [u32; 4]) -> String {
    let [fc, fco, fr, fro] = from;
    let [tc, tco, tr, tro] = to;
    format!(
        "<xdr:twoCellAnchor{mode}>\n  <!-- marker trivia -->\n  \
         <xdr:from><xdr:col>{fc}</xdr:col><xdr:colOff>{fco}</xdr:colOff><xdr:row>{fr}</xdr:row><xdr:rowOff>{fro}</xdr:rowOff></xdr:from>\n  \
         <xdr:to><xdr:col>{tc}</xdr:col><xdr:colOff>{tco}</xdr:colOff><xdr:row>{tr}</xdr:row><xdr:rowOff>{tro}</xdr:rowOff></xdr:to>\n  \
         <xdr:sp><xdr:nvSpPr><xdr:cNvPr id='{id}' name='Preserve &amp; shape'/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/></xdr:sp>\n  \
         <xdr:clientData/>\n</xdr:twoCellAnchor>"
    )
}

fn drawing(anchors: &str) -> String {
    format!("<xdr:wsDr xmlns:xdr='{DRAWING_NS}'>\n{anchors}\n</xdr:wsDr>")
}

fn attach(pkg: &mut Package, sheet: &str, path: &str) {
    let id = pkg
        .add_relationship(Some(sheet), REL, Target::Part(path.into()))
        .unwrap();
    let xml = String::from_utf8(pkg.read_part(sheet).unwrap()).unwrap();
    let tag = format!("<drawing xmlns:r='{R_NS}' r:id='{id}'/></worksheet>");
    pkg.set_part(sheet, xml.replace("</worksheet>", &tag).into_bytes())
        .unwrap();
}

fn book(anchors: &str, shared: bool) -> Vec<u8> {
    let mut pkg = Package::from_bytes(p1::book(
        &[
            ("Data", "<row r='3'><c r='B3'><v>7</v></c></row>"),
            ("Other", "<row r='4'><c r='A4'><v>9</v></c></row>"),
        ],
        "",
        "",
    ))
    .unwrap();
    pkg.add_part(
        PartNameRequest::Exact(DRAWING.into()),
        CT,
        drawing(anchors).into_bytes(),
    )
    .unwrap();
    attach(&mut pkg, DATA, DRAWING);
    if shared {
        attach(&mut pkg, OTHER, DRAWING);
        let rel_path = "xl/worksheets/_rels/sheet2.xml.rels";
        let rels = String::from_utf8(pkg.read_part(rel_path).unwrap()).unwrap();
        let upper = rels.replace("../drawings/drawing1.xml", "../DRAWINGS/drawing1.xml");
        assert_ne!(upper, rels);
        pkg.set_part(rel_path, upper.into_bytes()).unwrap();
    } else {
        pkg.add_part(
            PartNameRequest::Exact(OTHER_DRAWING.into()),
            CT,
            drawing(&anchor("", 1, FROM, TO)).into_bytes(),
        )
        .unwrap();
        attach(&mut pkg, OTHER, OTHER_DRAWING);
    }
    pkg.to_bytes().unwrap()
}

fn first_markers(xml: &str) -> [[u32; 4]; 2] {
    let document = XmlDocument::parse(xml.as_bytes()).unwrap();
    let anchor = document.root().elements().next().unwrap();
    ["from", "to"].map(|name| {
        let marker = anchor
            .elements()
            .find(|node| node.is(QName::new(DRAWING_NS, name)))
            .unwrap();
        ["col", "colOff", "row", "rowOff"].map(|coordinate| {
            marker
                .elements()
                .find(|node| node.is(QName::new(DRAWING_NS, coordinate)))
                .unwrap()
                .text()
                .parse::<u32>()
                .unwrap()
        })
    })
}

#[test]
fn row_and_column_inserts_move_and_stretch_the_standard_anchor() {
    let fixed = anchor(" editAs='absolute'", 2, FROM, TO);
    for mode in ["", " editAs='twoCell'", " editAs='  twoCell  '"] {
        let original = anchor(mode, 1, FROM, TO) + &fixed;
        let before = book(&original, false);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let mut sheet = wb.worksheet_mut("Data").unwrap();
        let rows = sheet.insert_rows(3, 2).unwrap();
        assert_eq!(
            rows.rewritten
                .iter()
                .filter(|item| item.part == DRAWING)
                .count(),
            1
        );
        sheet.insert_cols(2, 1).unwrap();
        let after = wb.to_bytes().unwrap();
        assert_l1_except(&before, &after, &[DATA, DRAWING]);
        let xml = text(&after, DRAWING);
        let from = [3, 21, 1, 22];
        let to = [7, 61, 7, 62];
        assert_eq!(first_markers(&xml), [from, to]);
        assert_eq!(xml, drawing(&(anchor(mode, 1, from, to) + &fixed)));

        let mut reopened = Workbook::from_bytes(after).unwrap();
        let mut sheet = reopened.worksheet_mut("Data").unwrap();
        sheet.delete_rows(3, 2).unwrap();
        sheet.delete_cols(2, 1).unwrap();
        assert_eq!(
            text(&reopened.to_bytes().unwrap(), DRAWING),
            drawing(&original)
        );
    }
}

#[test]
fn deleting_one_edge_clamps_only_that_axis_and_offset() {
    let before = book(&anchor("", 1, FROM, TO), false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    sheet.delete_rows(0, 3).unwrap();
    sheet.delete_cols(5, 3).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&before, &after, &[DATA, DRAWING]);
    let xml = text(&after, DRAWING);
    let from = [2, 21, 0, 0];
    let to = [5, 0, 2, 62];
    assert_eq!(first_markers(&xml), [from, to]);
    assert_eq!(xml, drawing(&anchor("", 1, from, to)));
}

#[test]
fn deleting_both_edges_refuses_without_moving_other_anchors() {
    let moving = anchor("", 2, [7, 0, 6, 0], [8, 0, 7, 0]);
    let before = book(&(moving + &anchor("", 1, FROM, TO)), false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    for result in [sheet.delete_rows(1, 5), sheet.delete_cols(2, 5)] {
        std::assert_matches!(result,
            Err(Error::ObjectInDeletedRange { part, what }) if part == DRAWING && what == "twoCellAnchor");
    }
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn wrapped_one_cell_and_shared_drawing_anchors_keep_existing_refusal() {
    let direct = anchor("", 1, FROM, TO);
    let wrapped = format!(
        "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'><mc:Fallback>{direct}</mc:Fallback></mc:AlternateContent>"
    );
    for (anchors, shared) in [
        (wrapped, false),
        (anchor(" editAs='oneCell'", 1, FROM, TO), false),
        (direct, true),
    ] {
        let before = book(&anchors, shared);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(1, 1),
            Err(Error::StructureBlocked { part, .. }) if part == DRAWING);
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[test]
fn drawing_at_grid_limit_cannot_be_shifted_off_sheet() {
    let before = book(&anchor("", 1, FROM, [16_383, 61, 1_048_575, 62]), false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    std::assert_matches!(sheet.insert_rows(5, 1), Err(Error::ShiftOffSheet { .. }));
    std::assert_matches!(sheet.insert_cols(6, 1), Err(Error::ShiftOffSheet { .. }));
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn absolute_anchors_keep_drawing_bytes_in_both_axes() {
    let native = concat!(
        "<xdr:absoluteAnchor><xdr:pos x='212' y='463'/><xdr:ext cx='2420' cy='1710'/>",
        "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id='2' name='Pinned'/><xdr:cNvSpPr/>",
        "</xdr:nvSpPr><xdr:spPr/></xdr:sp><xdr:clientData/></xdr:absoluteAnchor>",
    );
    let padded = anchor(" editAs=' &#x9;absolute&#xA; '", 1, FROM, TO) + native;
    for anchors in [native, &padded] {
        let before = book(anchors, false);
        let original = text(&before, DRAWING);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let mut sheet = wb.worksheet_mut("Data").unwrap();
        for result in [
            sheet.insert_rows(1, 1),
            sheet.insert_cols(2, 1),
            sheet.delete_rows(1, 5),
            sheet.delete_cols(2, 5),
        ] {
            assert!(result.unwrap().rewritten.iter().all(|item| item.part != DRAWING));
        }
        let after = wb.to_bytes().unwrap();
        assert_l1_except(&before, &after, &[DATA]);
        assert_eq!(text(&after, DRAWING), original);
    }
}

const DEFAULT: &str = "<sheetFormatPr defaultRowHeight='15'/>";

fn one_cell(from: [u32; 2], to: [u32; 2]) -> String {
    anchor(
        " editAs='oneCell'",
        1,
        [2, 21, from[0], from[1]],
        [6, 61, to[0], to[1]],
    )
}

fn with_rows(shape: &str, format: &str, rows: &str) -> Vec<u8> {
    let before = book(shape, false);
    let xml = text(&before, DATA).replace(
        "<sheetData><row r='3'><c r='B3'><v>7</v></c></row>",
        &format!("{format}<sheetData>{rows}"),
    );
    let mut pkg = Package::from_bytes(before).unwrap();
    pkg.set_part(DATA, xml.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

fn check_clamp(before: Vec<u8>, at: u32, count: u32, to: [u32; 2]) {
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    wb.worksheet_mut("Data")
        .unwrap()
        .delete_rows(at, count)
        .unwrap();
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&before, &after, &[DATA, DRAWING]);
    assert_eq!(text(&after, DRAWING), drawing(&one_cell([at, 0], to)));
}

#[test]
fn one_cell_excel_row_heights() {
    let shape = one_cell([3, 63500], [8, 25400]);
    for (heights, expected) in [
        ([15; 12], [5, 152400]),
        ([15, 21, 11, 24, 18, 27, 12, 20, 16, 19, 14, 30], [6, 66675]),
    ] {
        let rows = heights
            .iter()
            .enumerate()
            .map(|(i, h)| format!("<row r='{}' ht='{h}'/>", i + 1))
            .collect::<String>();
        check_clamp(with_rows(&shape, "", &rows), 1, 3, expected);
    }
}

#[test]
fn one_cell_floors_deleted_start_row_height() {
    // Only the old height includes row 4. Its 11 pt contribute 14 whole pixels.
    let shape = one_cell([3, 0], [4, 0]);
    check_clamp(
        with_rows(&shape, DEFAULT, "<row r='4' ht='11'/>"),
        1,
        3,
        [1, 14 * 9525],
    );
}

#[test]
fn one_cell_hidden_row_blocks_only_the_anchor_that_reaches_it() {
    let rows = "<row r='15' hidden='1'/>";
    let first = one_cell([3, 63500], [8, 25400]);
    check_clamp(with_rows(&first, DEFAULT, rows), 1, 3, [5, 152400]);

    // The second anchor ends on the hidden row. Neither edit may survive.
    let second = anchor(
        " editAs='oneCell'",
        2,
        [2, 21, 3, 63500],
        [6, 61, 14, 25400],
    );
    let before = with_rows(&format!("{first}{second}"), DEFAULT, rows);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let result = wb.worksheet_mut("Data").unwrap().delete_rows(1, 3);
    std::assert_matches!(result, Err(Error::StructureBlocked { part, .. }) if part == DRAWING);
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn one_cell_sparse_default_boundary_and_last_row() {
    let shape = one_cell([3, 100], [8, 100]);
    check_clamp(
        with_rows(&shape, DEFAULT, "<row r='4'/><row r='5' ht='30'/>"),
        1,
        3,
        [6, 0],
    );
    // The removed row is twice the default height. Its extra 20 pixels
    // carry the end through one more unrecorded row.
    check_clamp(
        with_rows(&shape, DEFAULT, "<row r='4' ht='30'/>"),
        1,
        3,
        [7, 0],
    );
    let shape = one_cell([1_048_574, 0], [1_048_575, 190499]);
    check_clamp(
        with_rows(&shape, DEFAULT, ""),
        1_048_574,
        1,
        [1_048_575, 190499],
    );
}

#[test]
fn one_cell_end_only_does_not_need_heights() {
    let before = book(&one_cell([0, 1], [3, 2]), false);
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    wb.worksheet_mut("Data").unwrap().delete_rows(1, 3).unwrap();
    assert_eq!(
        text(&wb.to_bytes().unwrap(), DRAWING),
        text(&before, DRAWING)
    );
}

#[test]
fn one_cell_refusals_are_atomic() {
    let shape = one_cell([3, 63500], [8, 25400]);
    for (format, rows, anchor, at, count) in [
        ("", "", shape.clone(), 1, 3),
        (DEFAULT, "<row r='6' hidden='true'/>", shape.clone(), 1, 3),
        (DEFAULT, "<row r='9' ht='0'/>", shape.clone(), 1, 3),
        (
            DEFAULT,
            "<row r='4' ht='30'/><row r='10' hidden='1'/>",
            shape.clone(),
            1,
            3,
        ),
        (
            "<sheetFormatPr defaultRowHeight='15' zeroHeight='1'/>",
            "",
            shape.clone(),
            1,
            3,
        ),
        (DEFAULT, "", shape.replace("63500", "-1"), 1, 3),
        (DEFAULT, "", shape.replace("25400", "190500"), 1, 3),
        (
            DEFAULT,
            "<row r='1048575' ht='30'/>",
            one_cell([1_048_574, 0], [1_048_575, 0]),
            1_048_574,
            1,
        ),
        (DEFAULT, "", one_cell([1_048_575, 0], [1_048_574, 0]), 1_048_575, 1),
    ] {
        let before = with_rows(&anchor, format, rows);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let result = wb.worksheet_mut("Data").unwrap().delete_rows(at, count);
        std::assert_matches!(result, Err(Error::StructureBlocked { part, .. }) if part == DRAWING);
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
    for count in [8, 1_048_575] {
        let before = with_rows(&shape, DEFAULT, "");
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let result = wb.worksheet_mut("Data").unwrap().delete_rows(1, count);
        std::assert_matches!(result, Err(Error::ObjectInDeletedRange { .. }));
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}
