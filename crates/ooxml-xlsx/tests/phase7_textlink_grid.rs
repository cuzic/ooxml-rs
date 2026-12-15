//! ADR-0018 L46: qualified absolute shape links follow surviving grid cells.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{Error, Workbook};

const DATA: &str = "xl/worksheets/sheet1.xml";
const OWNER: &str = "xl/worksheets/sheet2.xml";
const DRAWING: &str = "xl/drawings/drawing1.xml";
const CHART_SHAPES: &str = "xl/drawings/chartShapes1.xml";
const DRAWING_CT: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const CHART_SHAPES_CT: &str =
    "application/vnd.openxmlformats-officedocument.drawingml.chartshapes+xml";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CHART_DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chartDrawing";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn shape(prefix: &str, value: &str) -> String {
    format!(
        "<{prefix}:sp  macro = '&#65;' textlink=\"{value}\">\n <!-- keep shape text -->\n \
         <{prefix}:nvSpPr><{prefix}:cNvPr id='1' name='Label &amp; Text'/><{prefix}:cNvSpPr/></{prefix}:nvSpPr>\n \
         <{prefix}:spPr/>\n </{prefix}:sp>"
    )
}

fn drawing(shape: &str) -> String {
    format!(
        "<xdr:wsDr xmlns:xdr='{DRAWING_NS}' xmlns:mc='{MC_NS}'>\n\
         <xdr:absoluteAnchor><xdr:pos x='1' y='2'/><xdr:ext cx='3' cy='4'/>\n\
         {shape}\n<xdr:clientData/></xdr:absoluteAnchor>\n</xdr:wsDr>"
    )
}

fn chart_shapes(shape: &str) -> String {
    format!(
        "<c:userShapes xmlns:c='{CHART_NS}' xmlns:cdr='{CHART_DRAWING_NS}'>\n<cdr:relSizeAnchor>\n\
         <cdr:from><cdr:x>0</cdr:x><cdr:y>0</cdr:y></cdr:from>\n\
         <cdr:to><cdr:x>1</cdr:x><cdr:y>1</cdr:y></cdr:to>\n\
         {shape}\n</cdr:relSizeAnchor>\n</c:userShapes>"
    )
}

fn book(draw: &str, chart: &str, owner: &str) -> Vec<u8> {
    let mut package = Package::from_bytes(p1::book(
        &[
            (
                "Data é &amp; O'Neil",
                "<row r='8'><c r='D8'><v>7</v></c></row>",
            ),
            ("Other", "<row r='1'><c r='A1'><v>9</v></c></row>"),
        ],
        "",
        "",
    ))
    .unwrap();
    for (part, content_type, xml) in [
        (DRAWING, DRAWING_CT, draw),
        (CHART_SHAPES, CHART_SHAPES_CT, chart),
    ] {
        package
            .add_part(
                PartNameRequest::Exact(part.into()),
                content_type,
                xml.as_bytes().to_vec(),
            )
            .unwrap();
    }
    let id = package
        .add_relationship(
            Some(owner),
            &format!("{REL_NS}/drawing"),
            Target::Part(DRAWING.into()),
        )
        .unwrap();
    let xml = String::from_utf8(package.read_part(owner).unwrap()).unwrap();
    let drawing = format!("<drawing xmlns:r='{REL_NS}' r:id='{id}'/></worksheet>");
    package
        .set_part(owner, xml.replace("</worksheet>", &drawing).into_bytes())
        .unwrap();
    package.to_bytes().unwrap()
}

const CELL_LINK: &str = "'Data é &amp; O''Neil'!$D$8";

#[test]
fn row_and_column_edits_rewrite_both_link_kinds_locally() {
    let draw = drawing(&shape("xdr", CELL_LINK));
    let chart = chart_shapes(&shape("cdr", CELL_LINK));
    let input = book(&draw, &chart, OWNER);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    assert_eq!(wb.to_bytes().unwrap(), input);

    let report = wb.worksheet_by_index(0).unwrap().insert_rows(1, 2).unwrap();
    assert_eq!(
        report
            .rewritten
            .iter()
            .filter(|item| item.location == "sp@textlink")
            .count(),
        2
    );
    let bytes = wb.to_bytes().unwrap();
    assert_eq!(text(&bytes, DRAWING), draw.replace("$D$8", "$D$10"));
    assert_eq!(text(&bytes, CHART_SHAPES), chart.replace("$D$8", "$D$10"));
    assert_l1_except(&input, &bytes, &[DATA, DRAWING, CHART_SHAPES]);

    wb.worksheet_by_index(0).unwrap().insert_cols(1, 2).unwrap();
    let bytes = wb.to_bytes().unwrap();
    assert_eq!(text(&bytes, DRAWING), draw.replace("$D$8", "$F$10"));
    assert_eq!(text(&bytes, CHART_SHAPES), chart.replace("$D$8", "$F$10"));

    let mut wb = Workbook::from_bytes(bytes).unwrap();
    wb.worksheet_by_index(0).unwrap().delete_rows(1, 2).unwrap();
    wb.worksheet_by_index(0).unwrap().delete_cols(1, 2).unwrap();
    let bytes = wb.to_bytes().unwrap();
    assert_eq!(text(&bytes, DRAWING), draw);
    assert_eq!(text(&bytes, CHART_SHAPES), chart);
}

#[test]
fn deleted_relative_unqualified_and_wrapped_links_refuse_atomically() {
    let full = shape("xdr", CELL_LINK);
    let wrapped = format!(
        "<mc:AlternateContent><mc:Choice Requires='xdr'>{full}</mc:Choice>\
         <mc:Fallback>{full}</mc:Fallback></mc:AlternateContent>"
    );
    for (drawing_shape, owner, delete_target) in [
        (full, OWNER, true),
        (
            shape("xdr", &CELL_LINK.replace("$D$8", "$D8")),
            OWNER,
            false,
        ),
        (
            shape("xdr", &CELL_LINK.replace("$D$8", "D$8")),
            OWNER,
            false,
        ),
        (shape("xdr", "$D$8"), DATA, false),
        (shape("xdr", &format!("{CELL_LINK}:$E$9")), OWNER, false),
        (wrapped, OWNER, false),
    ] {
        let input = book(
            &drawing(&drawing_shape),
            &chart_shapes(&shape("cdr", "Other!$A$1")),
            owner,
        );
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let result = if delete_target {
            wb.worksheet_by_index(0).unwrap().delete_rows(7, 1)
        } else {
            wb.worksheet_by_index(0).unwrap().insert_rows(1, 1)
        };
        std::assert_matches!(result, Err(Error::StructureBlocked { .. }));
        assert_eq!(wb.to_bytes().unwrap(), input);
        wb.worksheet_by_index(0)
            .unwrap()
            .insert_rows(10, 1)
            .unwrap();
    }
}

#[test]
fn links_unaffected_by_the_edit_keep_their_part_bytes() {
    let draw = drawing(&shape("xdr", CELL_LINK));
    let chart = chart_shapes(&shape("cdr", "Other!$A$1"));
    let input = book(&draw, &chart, OWNER);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.worksheet_by_index(0).unwrap().insert_rows(9, 1).unwrap();
    let bytes = wb.to_bytes().unwrap();
    assert_l1_except(&input, &bytes, &[DATA]);
    assert_eq!(text(&bytes, DRAWING), draw);
    assert_eq!(text(&bytes, CHART_SHAPES), chart);
}

#[test]
fn a_sheet_rename_and_grid_edit_share_the_current_part_in_both_orders() {
    let draw = drawing(&shape("xdr", CELL_LINK));
    let chart = chart_shapes(&shape("cdr", CELL_LINK));
    let input = book(&draw, &chart, OWNER);
    for rename_first in [true, false] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        if rename_first {
            wb.rename_sheet("Data é & O'Neil", "Renamed Data").unwrap();
        }
        wb.worksheet_by_index(0).unwrap().insert_rows(1, 1).unwrap();
        if !rename_first {
            wb.rename_sheet("Data é & O'Neil", "Renamed Data").unwrap();
        }
        let bytes = wb.to_bytes().unwrap();
        assert_eq!(
            text(&bytes, DRAWING),
            draw.replace(CELL_LINK, "'Renamed Data'!$D$9")
        );
        assert_eq!(
            text(&bytes, CHART_SHAPES),
            chart.replace(CELL_LINK, "'Renamed Data'!$D$9")
        );
    }
}

#[cfg(feature = "fault-injection")]
#[test]
fn a_stale_plan_applies_neither_link_nor_grid_changes() {
    use ooxml_xlsx::ApplyStep;
    let draw = drawing(&shape("xdr", CELL_LINK));
    let chart = chart_shapes(&shape("cdr", CELL_LINK));
    let input = book(&draw, &chart, OWNER);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
    assert!(wb.worksheet_by_index(0).unwrap().insert_rows(1, 1).is_err());
    assert_eq!(wb.to_bytes().unwrap(), input);
    wb.worksheet_by_index(0).unwrap().insert_rows(1, 1).unwrap();
}

#[test]
fn one_plan_moves_the_anchor_and_its_text_link() {
    let draw = format!(
        "<xdr:wsDr xmlns:xdr='{DRAWING_NS}'><xdr:twoCellAnchor>\n\
         <xdr:from><xdr:col>1</xdr:col><xdr:colOff>33</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>12</xdr:rowOff></xdr:from>\n\
         <xdr:to><xdr:col>6</xdr:col><xdr:colOff>35</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>16</xdr:rowOff></xdr:to>\n\
         {}\n<xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>",
        shape("xdr", CELL_LINK),
    );
    let chart = chart_shapes(&shape("cdr", "Other!$A$1"));
    let input = book(&draw, &chart, DATA);
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.worksheet_by_index(0).unwrap().insert_rows(1, 2).unwrap();
    let bytes = wb.to_bytes().unwrap();
    let expected = draw
        .replace("<xdr:row>2</xdr:row>", "<xdr:row>4</xdr:row>")
        .replace("<xdr:row>6</xdr:row>", "<xdr:row>8</xdr:row>")
        .replace("$D$8", "$D$10");
    assert_eq!(text(&bytes, DRAWING), expected);
    assert_eq!(text(&bytes, CHART_SHAPES), chart);
}

#[test]
fn an_unsupported_chart_shape_link_blocks_otherwise_planned_drawing_changes() {
    let draw = drawing(&shape("xdr", CELL_LINK));
    let input = book(
        &draw,
        &chart_shapes(&shape("cdr", &CELL_LINK.replace("$D$8", "D$8"))),
        OWNER,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet_by_index(0).unwrap().insert_rows(1, 1),
        Err(Error::StructureBlocked { part, .. }) if part == CHART_SHAPES
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn three_d_self_external_and_off_sheet_links_preserve_existing_errors() {
    let chart = chart_shapes(&shape("cdr", "$D$8"));
    for (value, off_sheet) in [
        ("'Data é &amp; O''Neil:Other'!$D$8", false),
        ("'[0]Data é &amp; O''Neil'!$D$8", false),
        ("'Data é &amp; O''Neil'!$D$1048576", true),
    ] {
        let input = book(&drawing(&shape("xdr", value)), &chart, OWNER);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let result = wb.worksheet_by_index(0).unwrap().insert_rows(1, 1);
        if off_sheet {
            std::assert_matches!(result, Err(Error::ShiftOffSheet { .. }));
        } else {
            std::assert_matches!(result, Err(Error::UnrewritableReference { .. }));
        }
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}
