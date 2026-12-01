//! ADR-0018 §3.6.4: grid edits on standard chart references.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_xlsx::{Anchor, CellIndex, Chart, ChartType, Error, Series, Workbook};

const DATA: &str = "xl/worksheets/sheet1.xml";
const CHART: &str = "xl/charts/chart1.xml";

fn book() -> Workbook {
    let bytes = p1::book(
        &[
            (
                "Data",
                "<row r='2'><c r='B2'><v>10</v></c></row><row r='3'><c r='C3'><v>20</v></c></row>",
            ),
            ("Plot", "<row r='2'><c r='B2'><v>50</v></c></row>"),
        ],
        "",
        "",
    );
    let mut book = Workbook::from_bytes(bytes).unwrap();
    let chart = Chart::new(ChartType::Column)
        .series(Series::values("Data!$B$2:$B$3"))
        .series(Series::values("Plot!$B$2"));
    let at = |a1| CellIndex::parse(a1).unwrap();
    book.worksheet_mut("Plot")
        .unwrap()
        .insert_chart(Anchor::two_cell(at("E5"), at("H10")), &chart)
        .unwrap();
    book
}

#[test]
fn updates_only_chart_formula_bytes_across_rows_and_columns() {
    let mut book = book();
    let before = book.to_bytes().unwrap();
    let original = text(&before, CHART);
    let mut sheet = book.worksheet_mut("Data").unwrap();
    let rows = sheet.insert_rows(2, 1).unwrap();
    assert_eq!(
        rows.rewritten
            .iter()
            .filter(|item| item.part == CHART)
            .map(|item| (item.before.as_str(), item.after.as_str()))
            .collect::<Vec<_>>(),
        [("Data!$B$2:$B$3", "Data!$B$2:$B$4")]
    );
    sheet.insert_cols(1, 1).unwrap();
    let wide = book.to_bytes().unwrap();
    assert_l1_except(&before, &wide, &[DATA, CHART]);
    assert_eq!(
        text(&wide, CHART),
        original.replace("Data!$B$2:$B$3", "Data!$C$2:$C$4")
    );
    let mut book = Workbook::from_bytes(wide).unwrap();
    let mut sheet = book.worksheet_mut("Data").unwrap();
    sheet.delete_cols(1, 1).unwrap();
    sheet.delete_rows(2, 1).unwrap();
    assert_eq!(text(&book.to_bytes().unwrap(), CHART), original);
}

#[test]
fn chart_extension_text_uses_the_same_splices() {
    let before = book().to_bytes().unwrap();
    let markers = [
        "f",
        "sqref",
        "fullRef",
        "formulaRef",
        "datalabelsRange",
        "filteredSeriesTitle",
        "filteredCategoryTitle",
    ];
    let formulas = markers
        .map(|name| format!("<e:{name}>Data!B2:B3</e:{name}>"))
        .join("\n");
    let chart = text(&before, CHART).replace(
        "</c:chartSpace>",
        &format!(r#"<c:extLst><c:ext uri="{{test}}" xmlns:e="http://schemas.microsoft.com/office/drawing/2012/chart">{formulas}</c:ext></c:extLst></c:chartSpace>"#),
    );
    assert!(chart.contains("<e:f>"));
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before).unwrap();
    book.worksheet_mut("Data")
        .unwrap()
        .insert_rows(1, 1)
        .unwrap();
    assert_eq!(
        text(&book.to_bytes().unwrap(), CHART),
        chart
            .replace("Data!$B$2:$B$3", "Data!$B$3:$B$4")
            .replace("Data!B2:B3", "Data!B3:B4")
    );
}

#[test]
fn formula_splices_preserve_surrounding_markup_and_decoded_entities() {
    let before = book().to_bytes().unwrap();
    let original = "Data!$B$2:$B$3";
    let formula = "Data!$B$2:$B$3&amp;\"x\"<!-- keep -->";
    let chart = text(&before, CHART).replace(original, formula);
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before).unwrap();
    book.worksheet_mut("Data")
        .unwrap()
        .insert_rows(1, 1)
        .unwrap();
    assert_eq!(
        text(&book.to_bytes().unwrap(), CHART),
        chart.replace(original, "Data!$B$3:$B$4")
    );
}

#[test]
fn chart_formula_split_around_a_comment_is_written_once() {
    let before = book().to_bytes().unwrap();
    let chart = text(&before, CHART).replace("Data!$B$2:$B$3", "Data!$B$2<!-- keep -->:$B$3");
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before).unwrap();
    book.worksheet_mut("Data")
        .unwrap()
        .insert_rows(1, 1)
        .unwrap();
    assert_eq!(
        text(&book.to_bytes().unwrap(), CHART),
        chart.replace("Data!$B$2<!-- keep -->:$B$3", "Data!$B$3:$B$4<!-- keep -->")
    );
}

#[test]
fn deleted_range_refuses_even_with_an_existing_ref_error() {
    let before = book().to_bytes().unwrap();
    let chart = text(&before, CHART).replace("Data!$B$2:$B$3", "Data!#REF!,Data!$B$2:$B$3");
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        book.worksheet_mut("Data").unwrap().delete_rows(1, 2),
        Err(Error::ReferenceDeleted { part, .. }) if part == CHART
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn unsupported_chart_reference_refuses_without_committing_any_splice() {
    let before = book().to_bytes().unwrap();
    let chart = text(&before, CHART).replace(
        "</c:chartSpace>",
        "<unknown>Data!B2</unknown></c:chartSpace>",
    );
    assert!(chart.contains("<unknown>"));
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        book.worksheet_mut("Data").unwrap().insert_rows(1, 1),
        Err(Error::UnrewritableReference { part, .. }) if part == CHART
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn ambiguous_unqualified_chart_reference_refuses_when_its_position_could_change() {
    let before = book().to_bytes().unwrap();
    let chart = text(&before, CHART).replace("Data!$B$2:$B$3", "$B$2:$B$3");
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        book.worksheet_mut("Data").unwrap().insert_rows(1, 1),
        Err(Error::UnrewritableReference { part, .. }) if part == CHART
    );
    assert_eq!(book.to_bytes().unwrap(), before);

    book.worksheet_mut("Data")
        .unwrap()
        .insert_rows(3, 1)
        .unwrap();
    assert_eq!(text(&book.to_bytes().unwrap(), CHART), chart);
}

#[test]
fn qualified_external_references_keep_their_position_and_ambiguous_references_refuse() {
    for (formula, refuses) in [
        ("[1]Data!$B$2:$B$3", false),
        ("[0]Data!$B$2:$B$3", true),
        ("Data:Plot!$B$2:$B$3", true),
    ] {
        let before = book().to_bytes().unwrap();
        let chart = text(&before, CHART).replace("Data!$B$2:$B$3", formula);
        let before = p1::with_part(&before, CHART, &chart);
        let mut book = Workbook::from_bytes(before.clone()).unwrap();
        let result = book.worksheet_mut("Data").unwrap().insert_rows(1, 1);
        if refuses {
            std::assert_matches!(
                result,
                Err(Error::UnrewritableReference { part, .. }) if part == CHART
            );
            assert_eq!(book.to_bytes().unwrap(), before);
        } else {
            result.unwrap();
            assert_eq!(text(&book.to_bytes().unwrap(), CHART), chart);
        }
    }
}

#[test]
fn deleting_some_rows_shrinks_a_chart_range_inside_cdata() {
    let before = book().to_bytes().unwrap();
    let formula = "Data!$B$2:$B$3";
    let chart = text(&before, CHART).replace(formula, &format!("<![CDATA[{formula}]]>"));
    let before = p1::with_part(&before, CHART, &chart);
    let mut book = Workbook::from_bytes(before).unwrap();
    book.worksheet_mut("Data")
        .unwrap()
        .delete_rows(2, 1)
        .unwrap();
    assert_eq!(
        text(&book.to_bytes().unwrap(), CHART),
        chart.replace(&format!("<![CDATA[{formula}]]>"), "Data!$B$2:$B$2")
    );
}

#[test]
fn chart_on_a_chartsheet_can_reference_the_edited_worksheet() {
    let before = book().to_bytes().unwrap();
    let plot = "xl/worksheets/sheet2.xml";
    let sheet = text(&before, plot);
    let drawing_start = sheet.find("<drawing").unwrap();
    let drawing_end = drawing_start + sheet[drawing_start..].find("/>").unwrap() + 2;
    let chart_sheet = format!(
        r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetViews><sheetView workbookViewId="0"/></sheetViews>{}</chartsheet>"#,
        &sheet[drawing_start..drawing_end]
    );
    let types = text(&before, "[Content_Types].xml");
    let types = types.replace(
        &format!(r#"PartName="/{plot}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml""#),
        &format!(r#"PartName="/{plot}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml""#),
    );
    assert!(types.contains("spreadsheetml.chartsheet+xml"));
    let rels_part = "xl/_rels/workbook.xml.rels";
    let rels = text(&before, rels_part).replace(
        "relationships/worksheet\" Target=\"worksheets/sheet2.xml\"",
        "relationships/chartsheet\" Target=\"worksheets/sheet2.xml\"",
    );
    assert!(rels.contains("relationships/chartsheet"));
    let before = common::rebuild(
        &before,
        &[
            (plot, chart_sheet.into_bytes()),
            ("[Content_Types].xml", types.into_bytes()),
            (rels_part, rels.into_bytes()),
        ],
    );
    let chart = text(&before, CHART);
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(book.worksheet_mut("Plot"), Err(Error::NotAWorksheet(_)));
    book.worksheet_mut("Data")
        .unwrap()
        .insert_rows(1, 1)
        .unwrap();
    let after = book.to_bytes().unwrap();
    assert_eq!(
        text(&after, CHART),
        chart.replace("Data!$B$2:$B$3", "Data!$B$3:$B$4")
    );
    assert_l1_except(&before, &after, &[DATA, CHART]);
}
