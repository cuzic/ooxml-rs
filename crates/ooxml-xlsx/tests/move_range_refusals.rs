//! ADR-0041 § 1.4 / § 5: each refusal of `move_range` leaves the workbook byte-identical.

mod common;

use common::{p1, part, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{CellIndex, CellRange, Comment, Error, MoveReason, PersonId, Table, Workbook};

fn range(a1: &str) -> CellRange {
    CellRange::parse(a1).unwrap()
}

/// Runs the move and asserts that it refused and changed nothing.
fn refused(input: &[u8], sheet: &str, a1: &str, rows: i32, cols: i32, translate: bool) -> Error {
    let mut wb = Workbook::from_bytes(input.to_vec()).unwrap();
    let before = wb.to_bytes().unwrap();
    let err = wb
        .worksheet_mut(sheet)
        .unwrap()
        .move_range(range(a1), rows, cols, translate)
        .expect_err("the move must refuse");
    assert_eq!(wb.to_bytes().unwrap(), before, "{err:?}");
    err
}

fn reason(err: Error) -> MoveReason {
    match err {
        Error::MoveRefused { reason } => reason,
        other => panic!("not a MoveRefused: {other:?}"),
    }
}

#[test]
fn table_overlap_refuses() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().add_table(Table::new(range("A1:B3")).name("Sales")).unwrap();
    let input = wb.to_bytes().unwrap();
    // the destination meets the table
    assert!(matches!(reason(refused(&input, "Sheet1", "A5", -3, 0, false)), MoveReason::Table(_)));
    // the source meets it
    assert!(matches!(reason(refused(&input, "Sheet1", "B3", 0, 5, false)), MoveReason::Table(_)));
}

#[test]
fn pivot_table_location_refuses() {
    let input = std::fs::read(common::fixture("../../../reference/fixtures/xlsx/poi/ExcelPivotTableSample.xlsx")).unwrap();
    let names: Vec<String> = Workbook::from_bytes(input.clone()).unwrap().sheet_names().map(str::to_owned).collect();
    let mut found = 0;
    for name in names {
        // the pivot table of the sample sits at A3:D7 (or A3:B6): move a cell into it
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let before = wb.to_bytes().unwrap();
        let result = wb.worksheet_mut(&name).unwrap().move_range(range("A10"), -6, 0, false);
        if let Err(Error::MoveRefused { reason: MoveReason::Pivot(_) }) = result {
            found += 1;
        }
        if result.is_err() {
            assert_eq!(wb.to_bytes().unwrap(), before, "{name}");
        }
    }
    assert!(found >= 1, "no sheet refused as Pivot");
}

#[test]
fn threaded_comment_cell_refuses() {
    let mut wb = Workbook::new().unwrap();
    let person = wb.person("Ana", PersonId::None).unwrap();
    wb.worksheet().unwrap().add_comment(CellIndex::parse("A1").unwrap(), Comment::new("hi").by(&person)).unwrap();
    let input = wb.to_bytes().unwrap();
    assert!(matches!(reason(refused(&input, "Sheet1", "A1", 3, 0, false)), MoveReason::ThreadedComment(_)));
    // as the destination
    assert!(matches!(reason(refused(&input, "Sheet1", "A5", -4, 0, false)), MoveReason::ThreadedComment(_)));
}

#[test]
fn ambiguous_shared_group_refuses() {
    let book = p1::book(
        &[(
            "Data",
            "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='shared' ref='B1:B2' si='0'>A1</f></c></row>\
             <row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' ref='B2:B3' si='0'>A2</f></c></row>",
        )],
        "",
        "",
    );
    assert!(matches!(reason(refused(&book, "Data", "B1:B2", 0, 4, false)), MoveReason::SharedFormula(_)));
}

#[test]
fn data_table_input_cell_that_is_overwritten_refuses_l6() {
    let book = p1::book(
        &[(
            "Data",
            "<row r='1'><c r='A1'><v>1</v></c><c r='G1'><v>7</v></c></row>\
             <row r='3'><c r='C3'><f t='dataTable' ref='C3:C4' dt2D='0' dtr='0' r1='G1'/><v>1</v></c></row>",
        )],
        "",
        "",
    );
    // A1 -> G1 overwrites the input cell
    assert!(matches!(reason(refused(&book, "Data", "A1", 0, 6, false)), MoveReason::AttributeRef(r) if r.contains("L6")));
}

const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";
const RECORDS: &str = "xl/pivotCache/pivotCacheRecords1.xml";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const PIVOT_SAMPLE: &[u8] = include_bytes!("../../../reference/fixtures/xlsx/poi/ExcelPivotTableSample.xlsx");

fn pivot_book(source: &str) -> Vec<u8> {
    let mut pkg = Package::from_bytes(p1::book(
        &[("Data", "<row r='3'><c r='B3'><v>10</v></c></row><row r='5'><c r='D5'><v>20</v></c></row>"), ("Pivot", "")],
        "",
        "",
    ))
    .unwrap();
    let cache = text(PIVOT_SAMPLE, CACHE).replace(r#"<worksheetSource ref="A1:C4" sheet="Tabelle1"/>"#, source);
    assert!(cache.contains(source), "fixture drifted");
    for (name, kind, bytes) in [(CACHE, "pivotCacheDefinition", cache.into_bytes()), (RECORDS, "pivotCacheRecords", part(PIVOT_SAMPLE, RECORDS))] {
        pkg.add_part(
            PartNameRequest::Exact(name.into()),
            &format!("application/vnd.openxmlformats-officedocument.spreadsheetml.{kind}+xml"),
            bytes,
        )
        .unwrap();
    }
    pkg.add_relationship(Some(CACHE), &format!("{RELS}pivotCacheRecords"), Target::Part(RECORDS.into())).unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn pivot_cache_source_that_is_cut_in_part_refuses_l50() {
    let book = pivot_book("<worksheetSource ref='B3:D5' sheet='Data'/>");
    // the whole source follows
    let mut wb = Workbook::from_bytes(book.clone()).unwrap();
    wb.worksheet_mut("Data").unwrap().move_range(range("B3:D5"), 0, 4, false).unwrap();
    assert!(text(&wb.to_bytes().unwrap(), CACHE).contains("F3:H5"));
    // its right-hand column alone: partial
    assert!(matches!(reason(refused(&book, "Data", "D3:D5", 0, 4, false)), MoveReason::AttributeRef(r) if r.contains("L50")));
}

#[test]
fn consolidation_range_set_that_is_cut_in_part_refuses_l53() {
    let book = pivot_book(
        "<consolidation autoPage='1'><pages count='1'><page count='1'><pageItem name='x'/></page></pages>\
         <rangeSets count='1'><rangeSet i1='0' ref='B3:D5' sheet='Data'/></rangeSets></consolidation>",
    );
    assert!(matches!(reason(refused(&book, "Data", "D3:D5", 0, 4, false)), MoveReason::AttributeRef(r) if r.contains("L53")));
}

#[test]
fn off_sheet_lex_and_name_collision_refuse() {
    let cells = |b1: &str| format!("<row r='1'><c r='A1'><v>1</v></c></row><row r='2'><c r='B2'><f>{b1}</f></c></row>");
    // translate: B2 `=A1` moved up one row would read row 0
    let book = p1::book(&[("Data", &cells("A1"))], "", "");
    assert!(matches!(reason(refused(&book, "Data", "B2", -1, 0, true)), MoveReason::OffSheet(_)));
    // a formula the lexer cannot read
    let book = p1::book(&[("Data", &cells("\"unterminated"))], "", "");
    assert!(matches!(reason(refused(&book, "Data", "A1", 5, 0, false)), MoveReason::Lex(_)));
    // the reference to be shifted is spelled like a defined name
    let book = p1::book(&[("Data", &cells("A1"))], r#"<definedName name="A1">Data!$Z$1</definedName>"#, "");
    assert!(matches!(reason(refused(&book, "Data", "B2", 1, 0, true)), MoveReason::NameCollision(_)));
}

#[test]
fn implicit_intersection_in_a_table_column_formula_refuses() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().add_table(Table::new(range("A1:B3")).name("Sales")).unwrap();
    let bytes = wb.to_bytes().unwrap();
    let table = text(&bytes, "xl/tables/table1.xml");
    let patched = table.replacen(
        r#"<tableColumn id="1" name="Column1"/>"#,
        r#"<tableColumn id="1" name="Column1"><calculatedColumnFormula>ABS(E1:E2)</calculatedColumnFormula></tableColumn>"#,
        1,
    );
    assert_ne!(patched, table, "no tableColumn with children to patch: {table}");
    let input = p1::with_part(&bytes, "xl/tables/table1.xml", &patched);
    assert!(matches!(reason(refused(&input, "Sheet1", "E1:E2", 5, 0, false)), MoveReason::ImplicitIntersection(_)));
}

#[test]
fn an_unprefixed_name_that_the_move_touches_refuses() {
    let book = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")], r#"<definedName name="Loose">$A$1</definedName>"#, "");
    let err = refused(&book, "Data", "A1", 0, 3, false);
    assert!(matches!(err, Error::UnrewritableReference { .. }), "{err:?}");
}

const SHEET1: &str = "xl/worksheets/sheet1.xml";

/// A sheet with a cell at A1 and `tail` after its `sheetData`.
fn sheet_with_tail(tail: &str) -> Vec<u8> {
    let base = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")], "", "");
    let sheet = text(&base, SHEET1).replace("</sheetData>", &format!("</sheetData>{tail}"));
    common::rebuild(&base, &[(SHEET1, sheet.into_bytes())])
}

#[test]
fn query_table_sheet_refuses() {
    let base = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")], "", "");
    let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/queryTable" Target="../queryTables/queryTable1.xml"/></Relationships>"#.to_vec();
    let input = common::rebuild(&base, &[("xl/worksheets/_rels/sheet1.xml.rels", rels)]);
    assert!(matches!(reason(refused(&input, "Data", "A1", 0, 3, false)), MoveReason::Table(_)));
}

#[test]
fn xx_places_on_the_moved_sheet_refuse() {
    let mc = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"";
    for (label, tail) in [
        ("scenarios", "<scenarios><scenario name='s' count='1' user='u'><inputCells r='A1' val='1'/></scenario></scenarios>".to_owned()),
        ("dataConsolidate", "<dataConsolidate function='sum'/>".to_owned()),
        ("webPublishItems", "<webPublishItems count='1'><webPublishItem id='1' divId='d' sourceType='sheet' destinationFile='f.htm'/></webPublishItems>".to_owned()),
        ("AlternateContent", format!("<mc:AlternateContent {mc}><mc:Choice Requires='x'/></mc:AlternateContent>")),
    ] {
        let err = refused(&sheet_with_tail(&tail), "Data", "A1", 0, 3, false);
        assert!(matches!(err, Error::StructureBlocked { .. }), "{label}: {err:?}");
    }
    // an alternate-content block inside a row
    let base = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")], "", "");
    let sheet = text(&base, SHEET1).replace("</row>", &format!("<mc:AlternateContent {mc}><mc:Choice Requires='x'/></mc:AlternateContent></row>"));
    let input = common::rebuild(&base, &[(SHEET1, sheet.into_bytes())]);
    assert!(matches!(refused(&input, "Data", "A1", 0, 3, false), Error::StructureBlocked { .. }));
}

#[test]
fn a_control_linked_cell_in_the_block_refuses_and_one_elsewhere_does_not() {
    let controls = |linked: &str| {
        sheet_with_tail(&format!(
            "<controls><control shapeId='1' name='c' xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rId9'><controlPr linkedCell='{linked}'/></control></controls>"
        ))
    };
    assert!(matches!(refused(&controls("A1"), "Data", "A1", 0, 3, false), Error::StructureBlocked { .. }));
    // linked to the destination: the cell would be overwritten
    assert!(matches!(refused(&controls("D1"), "Data", "A1", 0, 3, false), Error::StructureBlocked { .. }));
    let mut wb = Workbook::from_bytes(controls("Z9")).unwrap();
    wb.worksheet_mut("Data").unwrap().move_range(range("A1"), 0, 3, false).unwrap();
}

#[test]
fn a_chart_ex_formula_that_the_move_would_change_refuses() {
    let base = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")], "", "");
    let chart = |formula: &str| {
        let mut pkg = Package::from_bytes(base.clone()).unwrap();
        pkg.add_part(
            PartNameRequest::Exact("xl/charts/chartEx1.xml".into()),
            "application/vnd.ms-office.chartex+xml",
            format!(r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:f>{formula}</cx:f></cx:chartSpace>"#).into_bytes(),
        )
        .unwrap();
        pkg.to_bytes().unwrap()
    };
    let err = refused(&chart("Data!A1"), "Data", "A1", 0, 3, false);
    assert!(matches!(err, Error::StructureBlocked { .. }), "{err:?}");
    // a reference the move does not touch is fine
    let mut wb = Workbook::from_bytes(chart("Data!Z9")).unwrap();
    wb.worksheet_mut("Data").unwrap().move_range(range("A1"), 0, 3, false).unwrap();
}

/// Rows out of order (row 2 before row 1) cannot be read through the index: the move refuses, as a
/// cell write does, and changes nothing (ADR-0041 D3, review M1).
#[test]
fn a_sheet_with_rows_out_of_order_refuses_the_move() {
    let book = p1::book(&[("Data", "<row r='2'><c r='A2'><v>3</v></c></row><row r='1'><c r='A1'><v>1</v></c></row>")], "", "");
    let err = refused(&book, "Data", "A1", 0, 3, false);
    assert!(matches!(err, Error::OutOfOrder(_)), "{err:?}");
}

/// #907: an inverted `CellRange` (public fields) is refused, with nothing dropped or flagged.
#[test]
fn inverted_range_refuses() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().cell_mut(0, 4).unwrap().set_formula("B2+1").unwrap();
    let input = wb.to_bytes().unwrap();
    let at = |a1: &str| CellIndex::parse(a1).unwrap();
    for (first, last) in [("C3", "B3"), ("B3", "B2"), ("C3", "B2"), ("B6", "B2"), ("E2", "B2"), ("E6", "B2")] {
        for (rows, cols) in [(0, 3), (0, 0)] {
            let mut wb = Workbook::from_bytes(input.clone()).unwrap();
            let r = CellRange { first: at(first), last: at(last) };
            let err = wb.worksheet_mut("Sheet1").unwrap().move_range(r, rows, cols, false).unwrap_err();
            assert!(matches!(err, Error::InvalidArgument { .. }), "{err:?}");
            assert_eq!(wb.to_bytes().unwrap(), input, "{first}:{last} by ({rows}, {cols})");
        }
    }
}
