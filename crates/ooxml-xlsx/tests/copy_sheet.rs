mod common;

use ooxml_core::{Package, PartNameRequest, RegistryPlan, Target};
use ooxml_xlsx::{CellValue, Error, SheetRef, Workbook};

const BOOK: &str = "xl/workbook.xml";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const SST: &str = "xl/sharedStrings.xml";
const CHAIN: &str = "xl/calcChain.xml";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn add_part(
    pkg: &mut Package,
    source: &str,
    rel: &str,
    part: &str,
    content_type: &str,
    data: &[u8],
) -> String {
    let mut plan = RegistryPlan::new(pkg);
    plan.add_part(pkg, PartNameRequest::Exact(part.into()), content_type, data)
        .unwrap();
    let kind = if rel.starts_with("http://") {
        rel.to_owned()
    } else {
        format!("{R}/{rel}")
    };
    let id = plan
        .add_relationship(pkg, Some(source), &kind, Target::Part(part.into()))
        .unwrap();
    pkg.apply(plan).unwrap();
    id
}

fn cache_book(initial_count: &str) -> Vec<u8> {
    let cells = concat!(
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c>",
        "<c r = 'B1'  t = 's'><f>SHEETS()</f><v>0</v></c>",
        "<c r=\"C1\"><f>Data!A1</f><v>5</v></c>",
        "<c r=\"D1\"><f>A1</f><v>5</v></c>",
        "<c r=\"E1\"><f>Local</f><v>5</v></c><c r=\"F1\"><f>ROW()</f><v>1</v></c></row>",
    );
    let names = concat!(
        "<definedName name='Local' localSheetId='0' comment='preserve me'>Data!$A$1</definedName>",
        "<definedName name='Global'>Data!$A$1</definedName>",
    );
    let input = common::p1::book(&[("Data", cells), ("Other", "")], names, "");
    let mut pkg = Package::from_bytes(input).unwrap();
    let original = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    let source = original.replace(
        "<sheetData>",
        "<sheetPr codeName='KeepInSource'/><sheetViews><sheetView workbookViewId='0' tabSelected='1'/></sheetViews><sheetData>",
    );
    pkg.set_part(SHEET, source.into_bytes()).unwrap();
    let ns = common::p1::SML;
    let sst =
        format!("<sst xmlns='{ns}'{initial_count} uniqueCount = '1'><si><t>seed</t></si></sst>");
    add_part(
        &mut pkg,
        BOOK,
        "sharedStrings",
        SST,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
        sst.as_bytes(),
    );
    let chain = format!("<calcChain xmlns='{ns}'><c r='B1' i='1'/></calcChain>");
    add_part(
        &mut pkg,
        BOOK,
        "calcChain",
        CHAIN,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml",
        chain.as_bytes(),
    );
    pkg.to_bytes().unwrap()
}

#[test]
fn copy_retains_source_scope_and_invalidates_copy_dependencies() {
    for count in [" count='2'", ""] {
        let before = cache_book(count);
        let mut wb = Workbook::from_bytes(before.clone()).unwrap();
        let report = wb
            .copy_sheet(SheetRef::Name("data"), "Copy Here", 0)
            .unwrap();
        assert_eq!(
            wb.sheet_names().collect::<Vec<_>>(),
            ["Copy Here", "Data", "Other"]
        );
        assert!(
            report
                .rewritten
                .iter()
                .any(|r| r.before == "Data!$A$1" && r.after == "'Copy Here'!$A$1")
        );
        let output = wb.to_bytes().unwrap();
        let target = common::p1::sheet_parts(&output)["Copy Here"].clone();
        let source_before = common::text(&before, SHEET);
        let source_after = common::text(&output, SHEET);
        let expected = source_before.replace(
            "<c r = 'B1'  t = 's'><f>SHEETS()</f><v>0</v></c>",
            "<c r = 'B1'><f>SHEETS()</f></c>",
        );
        assert_eq!(source_after, expected);
        assert!(!wb.package().contains(CHAIN));
        assert_eq!(
            common::part(&before, SST),
            common::part(&output, SST),
            "net SST delta is zero"
        );
        let target_text = common::text(&output, &target);
        assert!(!target_text.contains("tabSelected") && !target_text.contains("codeName"));
        assert!(target_text.contains("<f>Data!A1</f><v>5</v>"));
        for formula in ["SHEETS()", "A1", "Local", "ROW()"] {
            assert!(
                target_text.contains(&format!("<f>{formula}</f></c>")),
                "{target_text}"
            );
        }
        let read_back = common::calamine_cells(&output);
        assert_eq!(
            read_back["Copy Here"][&(0, 0)],
            calamine::Data::String("seed".into())
        );
        assert_eq!(read_back["Copy Here"][&(0, 2)], calamine::Data::Float(5.0));
        assert!(!read_back["Copy Here"].contains_key(&(0, 3)));
        assert!(!read_back["Data"].contains_key(&(0, 1)));
        let mut reopened = Workbook::from_bytes(output).unwrap();
        let copy = reopened.worksheet_ref(SheetRef::Index(0)).unwrap();
        assert_eq!(
            copy.cell(0, 0).unwrap().unwrap().value().unwrap(),
            CellValue::String("seed".into())
        );
        assert_eq!(
            copy.cell(0, 2).unwrap().unwrap().value().unwrap(),
            CellValue::Number(5.0)
        );
        assert_eq!(
            copy.cell(0, 3).unwrap().unwrap().value().unwrap(),
            CellValue::Empty
        );
    }
}

#[test]
fn count_is_adjusted_without_rewriting_other_sst_bytes() {
    for count in [" count='42'", ""] {
        let input = common::p1::book(
            &[("Data", "<row r='1'><c r='A1' t='s'><v>0</v></c></row>")],
            "",
            "",
        );
        let mut pkg = Package::from_bytes(input).unwrap();
        let ns = common::p1::SML;
        let sst =
            format!("<sst xmlns='{ns}'{count} uniqueCount = '1'><si><t>A &amp; B</t></si></sst>");
        add_part(
            &mut pkg,
            BOOK,
            "sharedStrings",
            SST,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
            sst.as_bytes(),
        );
        let before = pkg.to_bytes().unwrap();
        let mut workbook = Workbook::from_bytes(before.clone()).unwrap();
        workbook.copy_sheet(SheetRef::Index(0), "Copy", 1).unwrap();
        let after = workbook.to_bytes().unwrap();
        assert_eq!(common::part(&before, SHEET), common::part(&after, SHEET));
        assert_eq!(
            common::text(&after, SST),
            sst.replace("count='42'", "count=\"2\"")
        );
    }
}

#[test]
fn protected_or_unsupported_copy_is_byte_identical() {
    let protected = common::p1::book(
        &[("Data", "")],
        "",
        "<workbookProtection lockStructure='true'/>",
    );
    let mut book = Workbook::from_bytes(protected.clone()).unwrap();
    std::assert_matches!(
        book.copy_sheet(SheetRef::Index(0), "Copy", 1),
        Err(Error::Protected { .. })
    );
    assert_eq!(book.to_bytes().unwrap(), protected);

    let input = common::p1::book(&[("Data", "")], "", "");
    let mut pkg = Package::from_bytes(input).unwrap();
    add_part(
        &mut pkg,
        SHEET,
        "pivotTable",
        "xl/pivotTables/pivotTable1.xml",
        "application/xml",
        b"<pivotTableDefinition/>",
    );
    let before = pkg.to_bytes().unwrap();
    let mut book = Workbook::from_bytes(before.clone()).unwrap();
    std::assert_matches!(
        book.copy_sheet(SheetRef::Index(0), "Copy", 1),
        Err(Error::SheetHasUnsupportedParts { .. })
    );
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn copied_drawing_has_its_own_chart_and_shares_media() {
    const DRAWING: &str = "xl/drawings/drawing1.xml";
    const CHART: &str = "xl/charts/chart1.xml";
    const IMAGE: &str = "xl/media/image1.png";
    const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
    const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
    let input = common::p1::book(&[("Data", "")], "", "");
    let mut pkg = Package::from_bytes(input).unwrap();
    let drawing_open = format!("<xdr:wsDr xmlns:xdr='{XDR}' xmlns:c='{C}' xmlns:r='{R}'>");
    let drawing_id = add_part(
        &mut pkg,
        SHEET,
        "drawing",
        DRAWING,
        "application/vnd.openxmlformats-officedocument.drawing+xml",
        format!("{drawing_open}</xdr:wsDr>").as_bytes(),
    );
    let c = format!(
        "<c:chartSpace xmlns:c='{C}' xmlns:c15='http://schemas.microsoft.com/office/drawing/2012/chart'><c:chart><c:f>Data!$A$1:$A$2</c:f></c:chart><c:extLst><c:ext uri='{{example}}'><c15:f>Data!$B$2:$B$3</c15:f><c15:sqref>Data!$C$2:$C$3</c15:sqref></c:ext></c:extLst></c:chartSpace>"
    );
    let chart_id = add_part(
        &mut pkg,
        DRAWING,
        "chart",
        CHART,
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
        c.as_bytes(),
    );
    let d = format!("{drawing_open}<c:chart r:id='{chart_id}'/></xdr:wsDr>");
    pkg.set_part(DRAWING, d.as_bytes()).unwrap();
    add_part(
        &mut pkg,
        DRAWING,
        "image",
        IMAGE,
        "image/png",
        b"a shared media payload",
    );
    pkg.add_relationship(
        Some(DRAWING),
        &format!("{R}/hyperlink"),
        Target::External("https://example.org/data".into()),
    )
    .unwrap();
    let attachments = [
        (
            "http://schemas.microsoft.com/office/2011/relationships/chartStyle",
            "xl/charts/style1.xml",
            "application/vnd.ms-office.chartstyle+xml",
            b"<style/>".as_slice(),
        ),
        (
            "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle",
            "xl/charts/colors1.xml",
            "application/vnd.ms-office.chartcolorstyle+xml",
            b"<colorStyle/>".as_slice(),
        ),
        (
            "themeOverride",
            "xl/theme/themeOverride1.xml",
            "application/vnd.openxmlformats-officedocument.themeOverride+xml",
            b"<themeOverride/>".as_slice(),
        ),
        (
            "chartUserShapes",
            "xl/drawings/chartShapes1.xml",
            "application/vnd.openxmlformats-officedocument.drawingml.chartshapes+xml",
            b"<userShapes/>".as_slice(),
        ),
    ];
    for (rel, part, ct, data) in attachments {
        add_part(&mut pkg, CHART, rel, part, ct, data);
    }
    pkg.add_relationship(
        Some("xl/drawings/chartShapes1.xml"),
        &format!("{R}/image"),
        Target::Part(IMAGE.into()),
    )
    .unwrap();
    let source = String::from_utf8(pkg.read_part(SHEET).unwrap())
        .unwrap()
        .replace(
            "</worksheet>",
            &format!("<drawing xmlns:r='{R}' r:id='{drawing_id}'/></worksheet>"),
        );
    pkg.set_part(SHEET, source.as_bytes()).unwrap();
    let before = pkg.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let report = wb.copy_sheet(SheetRef::Index(0), "Other Data", 1).unwrap();
    let copy = wb
        .worksheet_ref(SheetRef::Index(1))
        .unwrap()
        .part_name()
        .to_owned();
    let rels = wb.package().relationships(&copy).unwrap();
    let drawing = rels.resolve(rels.by_id(&drawing_id).unwrap()).unwrap();
    assert_ne!(drawing, DRAWING);
    assert_eq!(wb.package().read_part(&drawing).unwrap(), d.as_bytes());
    let rels = wb.package().relationships(&drawing).unwrap();
    let chart = rels
        .resolve(rels.by_type(&format!("{R}/chart")).next().unwrap())
        .unwrap();
    assert_ne!(chart, CHART);
    assert_eq!(
        rels.resolve(rels.by_type(&format!("{R}/image")).next().unwrap())
            .as_deref(),
        Some(IMAGE)
    );
    assert_eq!(
        rels.by_type(&format!("{R}/hyperlink"))
            .next()
            .unwrap()
            .target,
        "https://example.org/data"
    );
    assert_eq!(report.rewritten.len(), 3);
    assert!(report.rewritten.iter().all(|rewrite| rewrite.part == chart));
    assert_eq!(
        wb.package().read_part(&chart).unwrap(),
        c.replace("Data!", "'Other Data'!").into_bytes(),
    );
    let chart_rels = wb.package().relationships(&chart).unwrap();
    for (rel, part, _, data) in attachments {
        let rel = if rel.starts_with("http://") {
            rel.to_owned()
        } else {
            format!("{R}/{rel}")
        };
        let cloned = chart_rels
            .resolve(chart_rels.by_type(&rel).next().unwrap())
            .unwrap();
        assert_ne!(cloned, part);
        assert_eq!(wb.package().read_part(&cloned).unwrap(), data);
        assert_eq!(wb.package().read_part(part).unwrap(), data);
        if rel.ends_with("/chartUserShapes") {
            let rels = wb.package().relationships(&cloned).unwrap();
            assert_eq!(
                rels.resolve(rels.by_type(&format!("{R}/image")).next().unwrap())
                    .as_deref(),
                Some(IMAGE)
            );
        }
    }
    let output = wb.to_bytes().unwrap();
    for part in [SHEET, DRAWING, CHART, IMAGE] {
        assert_eq!(
            common::part(&output, part),
            common::part(&before, part),
            "{part}"
        );
    }
    let dangling = replace_part(
        &before,
        DRAWING,
        &format!("r:id='{chart_id}'"),
        "r:id='missing'",
    );
    copy_must_refuse(dangling, "PartNotEditable");
    let embedded = replace_part(
        &before,
        CHART,
        "</c:chartSpace>",
        "<c:externalData/></c:chartSpace>",
    );
    copy_must_refuse(embedded, "PartNotEditable");
    let wrapped = replace_part(
        &before,
        DRAWING,
        "</xdr:wsDr>",
        "<m:AlternateContent xmlns:m='http://schemas.openxmlformats.org/markup-compatibility/2006'><m:Fallback><xdr:twoCellAnchor/></m:Fallback></m:AlternateContent></xdr:wsDr>",
    );
    copy_must_refuse(wrapped, "StructureBlocked");
    let unknown_chart_field = replace_part(
        &before,
        CHART,
        "</c:ext>",
        "<c15:unknown>Data!$A$1</c15:unknown></c:ext>",
    );
    copy_must_refuse(unknown_chart_field, "UnrewritableReference");

    let inside_unlinked_shape = replace_part(
        &before,
        DRAWING,
        "</xdr:wsDr>",
        "<xdr:sp><m:AlternateContent xmlns:m='http://schemas.openxmlformats.org/markup-compatibility/2006'><m:Fallback/></m:AlternateContent></xdr:sp></xdr:wsDr>",
    );
    let inside_linked_shape = replace_part(
        &inside_unlinked_shape,
        DRAWING,
        "<xdr:sp>",
        "<xdr:sp textlink='Data!A1'>",
    );
    copy_must_refuse(inside_linked_shape, "StructureBlocked");
    let empty_link = replace_part(
        &inside_unlinked_shape,
        DRAWING,
        "<xdr:sp>",
        "<xdr:sp textlink=' '>",
    );
    for input in [inside_unlinked_shape, empty_link] {
        let mut allowed = Workbook::from_bytes(input).unwrap();
        allowed
            .copy_sheet(SheetRef::Name("Data"), "Copy", 1)
            .unwrap();
    }
}

/// #608: a chart's user shape that links its text to the source sheet by name
/// (`cdr:sp/@textlink`, L46) follows the copy, as the drawing's `xdr:sp` does.
#[test]
fn copied_chart_text_box_link_follows_the_new_name() {
    const DRAWING: &str = "xl/drawings/drawing1.xml";
    const CHART: &str = "xl/charts/chart1.xml";
    const SHAPES: &str = "xl/drawings/chartShapes1.xml";
    const CDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/chartDrawing";
    let input = common::p1::book(&[("Data", ""), ("Other", "")], "", "");
    let mut pkg = Package::from_bytes(input).unwrap();
    let drawing_id = add_part(
        &mut pkg,
        SHEET,
        "drawing",
        DRAWING,
        "application/vnd.openxmlformats-officedocument.drawing+xml",
        b"<xdr:wsDr xmlns:xdr='http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing'/>",
    );
    add_part(
        &mut pkg,
        DRAWING,
        "chart",
        CHART,
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
        b"<c:chartSpace xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'/>",
    );
    let shapes = format!(
        "<cdr:userShapes xmlns:cdr='{CDR}'><cdr:sp textlink='Data!A1'/><cdr:sp textlink='Other!B2'/></cdr:userShapes>"
    );
    add_part(
        &mut pkg,
        CHART,
        "chartUserShapes",
        SHAPES,
        "application/vnd.openxmlformats-officedocument.drawingml.chartshapes+xml",
        shapes.as_bytes(),
    );
    let before = replace_part(
        &pkg.to_bytes().unwrap(),
        SHEET,
        "</worksheet>",
        &format!("<drawing xmlns:r='{R}' r:id='{drawing_id}'/></worksheet>"),
    );
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let report = wb.copy_sheet(SheetRef::Name("Data"), "Copy", 1).unwrap();
    let copy = wb
        .worksheet_ref(SheetRef::Name("Copy"))
        .unwrap()
        .part_name()
        .to_owned();
    let pkg = wb.package();
    let first = |source: &str, rel: &str| {
        let rels = pkg.relationships(source).unwrap();
        rels.resolve(rels.by_type(&format!("{R}/{rel}")).next().unwrap())
            .unwrap()
    };
    let chart = first(&first(&copy, "drawing"), "chart");
    let copied_shapes = first(&chart, "chartUserShapes");
    assert_ne!(copied_shapes, SHAPES);
    let output = wb.to_bytes().unwrap();
    assert_eq!(
        common::text(&output, &copied_shapes),
        shapes.replace("Data!A1", "Copy!A1")
    );
    assert!(report.rewritten.iter().any(|r| r.part == copied_shapes
        && r.location.ends_with("sp@textlink")
        && r.before == "Data!A1"
        && r.after == "Copy!A1"));
    for part in [SHEET, DRAWING, CHART, SHAPES] {
        assert_eq!(common::part(&output, part), common::part(&before, part), "{part}");
    }
}

#[test]
fn copied_table_identity_and_references_follow_the_new_name() {
    const TABLE: &str = "xl/tables/table1.xml";
    let cells = "<row r='2'><c r='B2'><f>SUM(Sales[Quantity])</f><v>4</v></c><c r='C2'><f>ROWS(Sales)</f><v>2</v></c></row>";
    let input = common::p1::book(
        &[("Data", cells)],
        r#"<definedName name="Sales2">Data!$A$1</definedName><definedName name="RowsLocal" localSheetId="0">ROWS(Sales)</definedName>"#,
        "",
    );
    let mut pkg = Package::from_bytes(input).unwrap();
    let ns = common::p1::SML;
    let source = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    let table = format!(
        "<table xmlns='{ns}' id='1' name='Sales' displayName='Sales' ref='A1:A2'><tableColumns count='1'><tableColumn id='1' name='Quantity'/></tableColumns></table>",
    );
    let id = add_part(
        &mut pkg,
        SHEET,
        "table",
        TABLE,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
        table.as_bytes(),
    );
    const DRAWING: &str = "xl/drawings/drawing1.xml";
    const CHART: &str = "xl/charts/chart1.xml";
    const SHAPES: &str = "xl/drawings/chartShapes1.xml";
    const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
    const CDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/chartDrawing";
    let drawing_id = add_part(
        &mut pkg, SHEET, "drawing", DRAWING, "application/vnd.openxmlformats-officedocument.drawing+xml",
        format!("<xdr:wsDr xmlns:xdr='{XDR}'><xdr:sp textlink='Sales[[#Totals],[Quantity]]'/></xdr:wsDr>").as_bytes(),
    );
    add_part(
        &mut pkg,
        DRAWING,
        "chart",
        CHART,
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
        b"<c:chartSpace xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'/>",
    );
    add_part(
        &mut pkg, CHART, "chartUserShapes", SHAPES, "application/vnd.openxmlformats-officedocument.drawingml.chartshapes+xml",
        format!("<cdr:userShapes xmlns:cdr='{CDR}'><cdr:sp textlink='Sales[[#Totals],[Quantity]]'/></cdr:userShapes>").as_bytes(),
    );
    let new_source = source.replace(
        "</worksheet>",
        &format!(
            "<tableParts count='1' xmlns:r='{R}'><tablePart r:id='{id}'/></tableParts></worksheet>"
        ),
    );
    let new_source = new_source.replace("<tableParts", "<conditionalFormatting sqref='B2'><cfRule type='expression' priority='1'><formula>ROWS(Sales)&gt;0</formula></cfRule></conditionalFormatting><dataValidations count='1'><dataValidation type='whole' sqref='D2'><formula1>ROWS(Sales)</formula1></dataValidation></dataValidations><tableParts");
    let new_source = new_source.replace(
        "<tableParts",
        &format!("<drawing xmlns:r='{R}' r:id='{drawing_id}'/><tableParts"),
    );
    pkg.set_part(SHEET, new_source.into_bytes()).unwrap();
    let before = pkg.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(before).unwrap();
    wb.copy_sheet(SheetRef::Index(0), "Copy", 1).unwrap();
    wb.copy_sheet(SheetRef::Name("Copy"), "Another", 2).unwrap();
    let out = wb.to_bytes().unwrap();
    for (part, id, name, label) in [
        ("xl/tables/table2.xml", "2", "Sales3", "Copy"),
        ("xl/tables/table3.xml", "3", "Sales4", "Another"),
    ] {
        let xml = common::text(&out, part);
        assert_eq!(
            xml,
            table.replace(
                "id='1' name='Sales' displayName='Sales'",
                &format!("id='{id}' name='{name}' displayName='{name}'")
            )
        );
        let mut reopened = Workbook::from_bytes(out.clone()).unwrap();
        let sheet = reopened.worksheet_ref(SheetRef::Name(label)).unwrap();
        let cell = sheet.cell(1, 1).unwrap().unwrap();
        assert_eq!(cell.formula().unwrap(), format!("SUM({name}[Quantity])"));
        let bare = sheet.cell(1, 2).unwrap().unwrap();
        assert_eq!(bare.formula().unwrap(), format!("ROWS({name})"));
        let xml = common::text(&out, sheet.part_name());
        assert!(xml.contains(&format!("<formula>ROWS({name})&gt;0</formula>")));
        assert!(xml.contains(&format!("<formula1>ROWS({name})</formula1>")));
        assert!(common::text(&out, BOOK).contains(&format!(">ROWS({name})</definedName>")));
        let idx = id.parse::<u32>().unwrap();
        for dst in [
            format!("xl/drawings/drawing{idx}.xml"),
            format!("xl/drawings/chartShapes{idx}.xml"),
        ] {
            assert!(
                common::text(&out, &dst)
                    .contains(&format!("textlink='{name}[[#Totals],[Quantity]]'")),
                "{dst}"
            );
        }
        assert_eq!(cell.value().unwrap(), CellValue::Empty);
    }
}

#[cfg(feature = "fault-injection")]
#[test]
fn copy_rebuild_failure_poisoning_is_consistent_with_sheet_insertion() {
    for step in [
        ooxml_xlsx::ApplyStep::StructuralRebuild,
        ooxml_xlsx::ApplyStep::StructuralReindex,
    ] {
        let input = common::p1::book(&[("Data", "")], "", "");
        let mut wb = Workbook::from_bytes(input).unwrap();
        wb.inject_apply_failure(step);
        std::assert_matches!(
            wb.copy_sheet(SheetRef::Index(0), "Copy", 1),
            Err(Error::Poisoned(_))
        );
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));
    }
}

#[test]
#[ignore = "needs the pinned local POI corpus: OOXML_XLSX_CORPUS=<dir>"]
fn copy_sheet_corpus() {
    use std::collections::BTreeMap;
    use std::path::Path;

    let dir = std::env::var("OOXML_XLSX_CORPUS").expect("OOXML_XLSX_CORPUS");
    let calamine =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/xlsx/calamine");
    let mut files: Vec<_> = [Path::new(&dir), &calamine]
        .into_iter()
        .flat_map(|dir| {
            std::fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
        })
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
        })
        .collect();
    files.sort();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let chunk_size = files.len().div_ceil(workers).max(1);
    let results = std::thread::scope(|scope| {
        let tasks: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| scope.spawn(|| copy_corpus_chunk(chunk)))
            .collect();
        let mut results = BTreeMap::new();
        for task in tasks {
            for (status, count) in task.join().unwrap() {
                *results.entry(status).or_insert(0) += count;
            }
        }
        results
    });
    eprintln!("worksheet copy corpus: {results:?}");
    assert!(results.get("accepted").copied().unwrap_or_default() > 0);
}

fn copy_corpus_chunk(files: &[std::path::PathBuf]) -> std::collections::BTreeMap<String, usize> {
    use std::collections::BTreeMap;
    let mut results = BTreeMap::new();
    for path in files {
        let input = std::fs::read(path).unwrap();
        let Ok(mut book) = Workbook::from_bytes(input.clone()) else {
            *results.entry("open refusal".to_owned()).or_insert(0) += 1;
            continue;
        };
        let positions = book.sheet_names().count();
        for pos in 0..positions {
            if book.worksheet_ref(SheetRef::Index(pos)).is_err() {
                *results.entry("non-worksheet".to_owned()).or_insert(0) += 1;
                continue;
            }
            let mut wb = book.fork();
            let before = wb.to_bytes().unwrap();
            let result = match wb.copy_sheet(SheetRef::Index(pos), "ooxml copy", pos + 1) {
                Ok(_) => {
                    let out = wb
                        .to_bytes()
                        .unwrap_or_else(|error| panic!("{path:?} sheet {pos}: {error}"));
                    let mut reopened = Workbook::from_bytes(out)
                        .unwrap_or_else(|error| panic!("{path:?} sheet {pos}: {error}"));
                    assert_eq!(
                        reopened
                            .worksheet_ref(SheetRef::Index(pos + 1))
                            .unwrap()
                            .name(),
                        "ooxml copy"
                    );
                    "accepted".to_owned()
                }
                Err(error) => {
                    assert_eq!(
                        wb.to_bytes().unwrap(),
                        before,
                        "{path:?} sheet {pos}: {error}"
                    );
                    if matches!(
                        error,
                        Error::Core(_) | Error::PartNotEditable { .. } | Error::Poisoned(_)
                    ) {
                        eprintln!("{path:?} sheet {pos}: {error}");
                    }
                    error.kind().to_owned()
                }
            };
            *results.entry(result).or_insert(0) += 1;
        }
    }
    results
}

#[test]
fn copy_preserves_people_and_rekeys_threads_and_vml() {
    const PERSON: &str = "http://schemas.microsoft.com/office/2017/10/relationships/person";
    const THREAD: &str =
        "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
    const XR: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
    use ooxml_core::{QName, XmlDocument};
    use ooxml_xlsx::{CellIndex, Comment, PersonId};

    fn related(pkg: &Package, source: &str, kind: &str) -> String {
        let rels = pkg.relationships(source).unwrap();
        rels.resolve(rels.by_type(kind).next().unwrap()).unwrap()
    }

    let mut wb = Workbook::new().unwrap();
    let person = wb.person("Copy Author", PersonId::None).unwrap();
    let at = CellIndex::parse("B2").unwrap();
    {
        let mut source = wb.worksheet_ref(SheetRef::Index(0)).unwrap();
        source
            .add_comment(at, Comment::new("Root").by(&person))
            .unwrap();
        source.reply(at, Comment::new("Reply").by(&person)).unwrap();
    }
    let people = related(wb.package(), BOOK, PERSON);
    let person_bytes = wb.package().read_part(&people).unwrap();
    let source_thread = related(wb.package(), SHEET, THREAD);
    let source_comment = related(wb.package(), SHEET, &format!("{R}/comments"));
    let source_vml = related(wb.package(), SHEET, &format!("{R}/vmlDrawing"));
    let originals = [&source_thread, &source_comment, &source_vml]
        .map(|part| wb.package().read_part(part).unwrap());

    wb.copy_sheet(SheetRef::Index(0), "Copy", 1).unwrap();
    let copy = wb
        .worksheet_ref(SheetRef::Index(1))
        .unwrap()
        .part_name()
        .to_owned();
    let thread = related(wb.package(), &copy, THREAD);
    let notes = related(wb.package(), &copy, &format!("{R}/comments"));
    let vml = related(wb.package(), &copy, &format!("{R}/vmlDrawing"));
    assert_ne!(thread, source_thread);
    assert_ne!(notes, source_comment);
    assert_ne!(vml, source_vml);
    assert_eq!(related(wb.package(), BOOK, PERSON), people);
    assert_eq!(wb.package().read_part(&people).unwrap(), person_bytes);

    let thread = XmlDocument::parse(&wb.package().read_part(&thread).unwrap()).unwrap();
    let entries: Vec<_> = thread.root().elements().collect();
    let root_id = entries[0].attr(QName::new("", "id")).unwrap();
    assert_eq!(entries[1].attr(QName::new("", "parentId")), Some(root_id));
    assert!(
        entries
            .iter()
            .all(|entry| entry.attr(QName::new("", "personId")) == Some(person.id()))
    );
    assert!(!String::from_utf8_lossy(&originals[0]).contains(root_id));
    let notes = XmlDocument::parse(&wb.package().read_part(&notes).unwrap()).unwrap();
    let note = notes
        .root()
        .elements()
        .find(|n| n.name().local() == "commentList")
        .unwrap()
        .elements()
        .next()
        .unwrap();
    assert_eq!(note.attr(QName::new(XR, "uid")), Some(root_id));
    let author = notes
        .root()
        .elements()
        .find(|n| n.name().local() == "authors")
        .unwrap()
        .elements()
        .next()
        .unwrap();
    assert_eq!(author.text(), format!("tc={root_id}"));

    let source_vml_text = String::from_utf8_lossy(&originals[2]);
    assert!(source_vml_text.contains("_x0000_s1025"));
    let out_vml = String::from_utf8(wb.package().read_part(&vml).unwrap()).unwrap();
    assert!(out_vml.contains("_x0000_s2049"));
    assert!(!out_vml.contains("_x0000_s1025"));
    // #867: only the shape's id and o:spid are rekeyed; the shapetype's o:spt stays
    assert_eq!(
        out_vml,
        source_vml_text
            .replace("_x0000_s1025", "_x0000_s2049")
            .replace(r#"data="1""#, r#"data="2""#)
    );
    for (part, bytes) in [&source_thread, &source_comment, &source_vml]
        .into_iter()
        .zip(originals)
    {
        assert_eq!(wb.package().read_part(part).unwrap(), bytes);
    }
}

fn mapped_table_book(kind: &str, map_id: u32) -> Vec<u8> {
    const TABLE: &str = "xl/tables/table1.xml";
    const MAPS: &str = "xl/xmlMaps.xml";
    let input = common::p1::book(&[("Data", "")], "", "");
    let mut pkg = Package::from_bytes(input).unwrap();
    let ns = common::p1::SML;
    let table = format!(
        "<table xmlns='{ns}' id='1' name='Mapped' displayName='Mapped' ref='A1:A2' tableType='{kind}'><tableColumns count='1'><tableColumn id='1' name='Value'><xmlColumnPr mapId='{map_id}' xpath='/Data/Value' xmlDataType='string'/></tableColumn></tableColumns></table>"
    );
    let table_id = add_part(
        &mut pkg,
        SHEET,
        "table",
        TABLE,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
        table.as_bytes(),
    );
    let mapping = format!(
        "<MapInfo xmlns='{ns}' SelectionNamespaces=''><Map ID='4' Name='DataMap' RootElement='Data' SchemaID='s1'/></MapInfo>"
    );
    add_part(
        &mut pkg,
        BOOK,
        "xmlMaps",
        MAPS,
        "application/xml",
        mapping.as_bytes(),
    );
    let source = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    let with_table = source.replace("</worksheet>", &format!("<tableParts count='1' xmlns:r='{R}'><tablePart r:id='{table_id}'/></tableParts></worksheet>"));
    pkg.set_part(SHEET, with_table.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn copy_resolves_mapped_tables_without_editing_workbook_maps() {
    let input = mapped_table_book("xml", 4);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.copy_sheet(SheetRef::Index(0), "Copy", 1).unwrap();
    let output = wb.to_bytes().unwrap();
    assert_eq!(
        common::part(&output, "xl/xmlMaps.xml"),
        common::part(&input, "xl/xmlMaps.xml")
    );
    assert_eq!(
        common::part(&output, "xl/tables/table1.xml"),
        common::part(&input, "xl/tables/table1.xml")
    );
    let table = common::text(&output, "xl/tables/table2.xml");
    assert!(table.contains("id='2' name='Mapped2' displayName='Mapped2'"));
    assert!(table.contains("mapId='4' xpath='/Data/Value' xmlDataType='string'"));
    let mut reopened = Workbook::from_bytes(output).unwrap();
    assert_eq!(
        reopened.worksheet_ref(SheetRef::Index(1)).unwrap().name(),
        "Copy"
    );
}

#[test]
fn unresolvable_mapping_and_query_table_refusals_are_byte_identical() {
    for (kind, map) in [("xml", 5), ("queryTable", 4)] {
        let input = mapped_table_book(kind, map);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(
            wb.copy_sheet(SheetRef::Index(0), "Copy", 1),
            Err(Error::PartNotEditable { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
    const MAPS: &str = "xl/xmlMaps.xml";
    let input = mapped_table_book("xml", 4);
    let duplicate_id = replace_part(
        &input,
        MAPS,
        "</MapInfo>",
        "<Map ID='4' Name='AlsoData' RootElement='Data' SchemaID='s1'/></MapInfo>",
    );
    copy_must_refuse(duplicate_id, "PartNotEditable");

    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    pkg.add_relationship(
        Some(BOOK),
        &format!("{R}/xmlMaps"),
        Target::Part(MAPS.into()),
    )
    .unwrap();
    copy_must_refuse(pkg.to_bytes().unwrap(), "PartNotEditable");

    let mut pkg = Package::from_bytes(input).unwrap();
    pkg.remove_parts(&[MAPS], &[&format!("{R}/xmlMaps")])
        .unwrap();
    copy_must_refuse(pkg.to_bytes().unwrap(), "PartNotEditable");
}

fn replace_part(input: &[u8], part: &str, old: &str, new: &str) -> Vec<u8> {
    common::rebuild(input, &[(part, common::patched(input, part, old, new))])
}

fn copy_must_refuse(input: Vec<u8>, expected: &str) {
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let error = wb
        .copy_sheet(SheetRef::Name("Data"), "Copy", 1)
        .unwrap_err();
    assert_eq!(error.kind(), expected, "{error}");
    assert_eq!(wb.to_bytes().unwrap(), input, "{error}");
}

#[test]
fn copy_registry_refusals_leave_every_byte() {
    const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    const X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
    let baseline = common::p1::book(&[("Data", "")], "", "");
    for element in [
        "<scenarios/>",
        "<dataConsolidate/>",
        "<webPublishItems/>",
        "<controls/>",
        "<oleObjects/>",
        &format!("<m:AlternateContent xmlns:m='{MC}'/>"),
        &format!(
            "<extLst><ext uri='{{F7C9EE02-42E1-4005-9D12-6889AFFD525C}}'><x:webExtensions xmlns:x='{X15}'/></ext></extLst>"
        ),
    ] {
        let input = replace_part(
            &baseline,
            SHEET,
            "</worksheet>",
            &format!("{element}</worksheet>"),
        );
        copy_must_refuse(input, "StructureBlocked");
    }
    for data in [
        format!("<m:AlternateContent xmlns:m='{MC}'/>"),
        format!("<row r='1'><m:AlternateContent xmlns:m='{MC}'/></row>"),
        format!("<row r='1'><c r='A1'><m:AlternateContent xmlns:m='{MC}'/></c></row>"),
    ] {
        let input = common::p1::book(&[("Data", &data)], "", "");
        copy_must_refuse(input, "StructureBlocked");
    }
    let web =
        "<webPublishObjects><webPublishObject id='1' sourceObject='Data!A1'/></webPublishObjects>";
    let input = common::p1::book(&[("Data", "")], "", web);
    copy_must_refuse(input, "StructureBlocked");

    let mut pkg = Package::from_bytes(baseline.clone()).unwrap();
    let mut plan = RegistryPlan::new(&pkg);
    plan.add_part(
        &pkg,
        PartNameRequest::Exact("xl/activeX/activeX1.bin".into()),
        "application/vnd.ms-office.activeX",
        b"opaque".as_slice(),
    )
    .unwrap();
    pkg.apply(plan).unwrap();
    copy_must_refuse(pkg.to_bytes().unwrap(), "BinaryReferencesPossible");

    let mut pkg = Package::from_bytes(baseline).unwrap();
    let ns = common::p1::SML;
    let volatile = format!(
        "<volTypes xmlns='{ns}'><volType type='realTimeData'><main first='topic'><tp><v>0</v><tr r='A1' s='1'/></tp></main></volType></volTypes>"
    );
    add_part(
        &mut pkg,
        BOOK,
        "volatileDependencies",
        "xl/volatileDependencies.xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.volatileDependencies+xml",
        volatile.as_bytes(),
    );
    copy_must_refuse(pkg.to_bytes().unwrap(), "StructureBlocked");
    let base = common::p1::book(&[("Data", ""), ("Other", "")], "", "");
    let mut pkg = Package::from_bytes(base.clone()).unwrap();
    let unrelated = volatile.replace("s='1'", "s='2'");
    add_part(
        &mut pkg,
        BOOK,
        "volatileDependencies",
        "xl/volatileDependencies.xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.volatileDependencies+xml",
        unrelated.as_bytes(),
    );
    let mut book = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    book.copy_sheet(SheetRef::Name("Data"), "Copy", 1).unwrap();

    let mut pkg = Package::from_bytes(base).unwrap();
    add_part(
        &mut pkg,
        BOOK,
        "revisionHeaders",
        "xl/revisions/revisionHeaders.xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.revisionHeaders+xml",
        b"<headers/>",
    );
    copy_must_refuse(pkg.to_bytes().unwrap(), "SharedWorkbook");
}

#[test]
fn copy_refuses_unregistered_reference_paths_under_extensions() {
    let base = common::p1::book(&[("Data", "")], "", "");
    for (uri, element) in [
        (
            "unknown",
            "<xm:f xmlns:xm='http://schemas.microsoft.com/office/excel/2006/main'>Data!$A$1</xm:f>",
        ),
        ("unknown", "<foo ref='A1:B2'/>"),
        (
            "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}",
            "<foo><xm:f xmlns:xm='http://schemas.microsoft.com/office/excel/2006/main'>A1</xm:f></foo>",
        ),
    ] {
        let extension = format!("<extLst><ext uri='{uri}'>{element}</ext></extLst>");
        let input = replace_part(
            &base,
            SHEET,
            "</worksheet>",
            &format!("{extension}</worksheet>"),
        );
        copy_must_refuse(input, "UnrewritableReference");
    }
    let input = replace_part(
        &base,
        SHEET,
        "</worksheet>",
        "<extLst><ext uri='unknown'><foo>uninterpreted</foo></ext></extLst></worksheet>",
    );
    let original = common::part(&input, SHEET);
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.copy_sheet(SheetRef::Name("Data"), "Copy", 1).unwrap();
    assert_eq!(
        wb.package().read_part("xl/worksheets/sheet2.xml").unwrap(),
        original
    );
}

#[test]
fn copy_refuses_vml_control_formula_and_malformed_vml() {
    let baseline = common::p1::book(&[("Data", "")], "", "");
    for vml in [
        "<xml xmlns:x='urn:schemas-microsoft-com:office:excel'><x:ClientData><x:FmlaLink>Data!A1</x:FmlaLink></x:ClientData></xml>",
        "<xml><br></xml>",
    ] {
        let mut pkg = Package::from_bytes(baseline.clone()).unwrap();
        add_part(
            &mut pkg,
            SHEET,
            "vmlDrawing",
            "xl/drawings/vmlDrawing1.vml",
            "application/vnd.openxmlformats-officedocument.vmlDrawing",
            vml.as_bytes(),
        );
        let error = if vml.contains("FmlaLink") {
            "StructureBlocked"
        } else {
            "PartNotEditable"
        };
        copy_must_refuse(pkg.to_bytes().unwrap(), error);
    }
}

#[test]
fn copy_preserves_internal_relationship_hyperlink() {
    let base = common::p1::book(&[("Data", "")], "", "");
    let mut pkg = Package::from_bytes(base).unwrap();
    let id = pkg
        .add_relationship(
            Some(SHEET),
            &format!("{R}/hyperlink"),
            Target::External("#Data!A1".into()),
        )
        .unwrap();
    let related = "xl/worksheets/_rels/sheet1.xml.rels";
    let before = String::from_utf8(pkg.read_part(related).unwrap()).unwrap();
    let internal = before.replace(r#" TargetMode="External""#, "");
    assert_ne!(before, internal);
    pkg.set_part(related, internal.as_bytes()).unwrap();
    let xml = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap().replace(
        "</worksheet>",
        &format!("<hyperlinks xmlns:r='{R}'><hyperlink ref='A1' r:id='{id}' location='Data!A1'/></hyperlinks></worksheet>"),
    );
    pkg.set_part(SHEET, xml.as_bytes()).unwrap();

    let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    wb.copy_sheet(SheetRef::Name("Data"), "Copy", 1).unwrap();
    let part = wb
        .worksheet_ref(SheetRef::Name("Copy"))
        .unwrap()
        .part_name()
        .to_owned();
    let rels = wb.package().relationships(&part).unwrap();
    let hyperlink = rels.by_id(&id).unwrap();
    assert_eq!(hyperlink.target, "#Data!A1");
    assert_eq!(hyperlink.target_mode, ooxml_core::opc::TargetMode::Internal);
    assert_eq!(wb.package().read_part(&part).unwrap(), xml.as_bytes());
}

#[test]
fn copy_retargets_sparklines_and_leaves_values_and_source_unchanged() {
    const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";
    const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
    let input = common::p1::book(&[("Data", "")], "", "");
    let worksheet = format!(
        "<extLst><ext uri='{{05C60535-1F16-4fd2-B633-F4F36F0B64E0}}'><x14:sparklineGroups xmlns:x14='{X14}' xmlns:xm='{XM}'><x14:sparklineGroup><x14:sparklines><x14:sparkline><xm:f>Data!A1:A2</xm:f><xm:sqref>B1</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst></worksheet>",
    );
    let input = replace_part(&input, SHEET, "</worksheet>", &worksheet);
    let original = common::part(&input, SHEET);
    let mut wb = Workbook::from_bytes(input).unwrap();
    let report = wb
        .copy_sheet(SheetRef::Name("Data"), "New Data", 1)
        .unwrap();
    assert_eq!(report.rewritten.len(), 1);
    assert_eq!(report.rewritten[0].after, "'New Data'!A1:A2");
    assert_eq!(wb.package().read_part(SHEET).unwrap(), original);
    let part = wb
        .worksheet_ref(SheetRef::Name("New Data"))
        .unwrap()
        .part_name()
        .to_owned();
    let expected = String::from_utf8(original)
        .unwrap()
        .replace("Data!A1:A2", "'New Data'!A1:A2");
    assert_eq!(
        wb.package().read_part(&part).unwrap(),
        expected.into_bytes()
    );
}

#[test]
fn copy_preserves_active_sheet_and_updates_app_titles() {
    use ooxml_xlsx::SheetState;
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Hidden", 1).unwrap();
    wb.worksheet_ref(SheetRef::Name("Hidden"))
        .unwrap()
        .cell_mut(2, 1)
        .unwrap()
        .set_string("unsaved edit")
        .unwrap();
    wb.set_sheet_state("Hidden", SheetState::Hidden).unwrap();
    wb.copy_sheet(SheetRef::Name("Hidden"), "Copy", 0).unwrap();
    assert_eq!(wb.sheet_state("Copy").unwrap(), SheetState::Visible);
    assert_eq!(wb.sheet_state("Hidden").unwrap(), SheetState::Hidden);
    assert_eq!(
        wb.worksheet_ref(SheetRef::Name("Copy"))
            .unwrap()
            .cell(2, 1)
            .unwrap()
            .unwrap()
            .value()
            .unwrap(),
        CellValue::String("unsaved edit".into()),
    );
    let output = wb.to_bytes().unwrap();
    let workbook = common::text(&output, BOOK);
    assert!(workbook.contains("activeTab=\"1\""), "{workbook}");
    let props = common::text(&output, "docProps/app.xml");
    let copy = props.find(">Copy<").unwrap();
    let original = props.find(">Sheet1<").unwrap();
    assert!(copy < original);
}

#[test]
fn copying_between_3d_endpoints_preserves_formula_text_and_strips_cache() {
    let formula = "<row r='1'><c r='A1'><f>SUM(Data:End!A1)</f><v>9</v></c></row>";
    let input = common::p1::book(&[("Data", ""), ("End", ""), ("Other", formula)], "", "");
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.copy_sheet(SheetRef::Name("Data"), "Inside", 1).unwrap();
    let outer = wb.worksheet_ref(SheetRef::Name("Other")).unwrap();
    let value = outer.cell(0, 0).unwrap().unwrap();
    assert_eq!(value.formula().as_deref(), Some("SUM(Data:End!A1)"));
    assert_eq!(value.value().unwrap(), CellValue::Empty);
}

#[test]
fn copied_links_and_local_names_retarget_only_single_sheet_references() {
    const DRAWING: &str = "xl/drawings/drawing1.xml";
    let names = "<definedName name='Span' localSheetId='0'>SUM(Data:Last!A1)+Data!B1</definedName>";
    for position in [1, 3] {
        let input = common::p1::book(&[("Data", ""), ("Middle", ""), ("Last", "")], names, "");
        let mut pkg = Package::from_bytes(input).unwrap();
        let drawing = concat!(
            "<xdr:wsDr xmlns:xdr='http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing'>",
            "<xdr:sp textlink='Data!A1'/><xdr:sp textlink='Last:Data!B2'/>",
            "<xdr:sp textlink='Middle!C3'/></xdr:wsDr>"
        );
        let id = add_part(
            &mut pkg,
            SHEET,
            "drawing",
            DRAWING,
            "application/vnd.openxmlformats-officedocument.drawing+xml",
            drawing.as_bytes(),
        );
        let before = replace_part(
            &pkg.to_bytes().unwrap(),
            SHEET,
            "</worksheet>",
            &format!("<drawing xmlns:r='{R}' r:id='{id}'/></worksheet>"),
        );
        let mut wb = Workbook::from_bytes(before).unwrap();
        let report = wb.copy_sheet(SheetRef::Index(0), "Copy", position).unwrap();
        let output = wb.to_bytes().unwrap();
        assert_eq!(common::text(&output, DRAWING), drawing);
        assert_eq!(
            common::text(&output, "xl/drawings/drawing2.xml"),
            drawing.replace("Data!A1", "Copy!A1")
        );
        assert!(
            report
                .rewritten
                .iter()
                .any(|r| r.location.ends_with("@textlink")
                    && r.before == "Data!A1"
                    && r.after == "Copy!A1")
        );
        let book = common::text(&output, BOOK);
        assert!(book.contains("SUM(Data:Last!A1)+Data!B1"));
        assert!(book.contains("SUM(Data:Last!A1)+Copy!B1"));
    }
}

#[test]
fn copied_table_avoids_cell_addresses_and_checks_utf16_length() {
    let input = mapped_table_book("xml", 4);
    let renamed = |name: &str| {
        replace_part(
            &input,
            "xl/tables/table1.xml",
            "name='Mapped' displayName='Mapped'",
            &format!("name='{name}' displayName='{name}'"),
        )
    };
    let mut wb = Workbook::from_bytes(renamed("Tbl")).unwrap();
    for (position, expected) in [(1, "Tbl_2"), (2, "Tbl_3")] {
        wb.copy_sheet(SheetRef::Index(0), &format!("Copy{position}"), position)
            .unwrap();
        let table = common::text(
            &wb.to_bytes().unwrap(),
            &format!("xl/tables/table{}.xml", position + 1),
        );
        assert!(table.contains(&format!("name='{expected}' displayName='{expected}'")));
    }
    let limit = format!("{}a", "𐐀".repeat(127));
    copy_must_refuse(renamed(&limit), "InvalidTableName");
}

#[test]
fn copy_invalidates_scalar_guards_before_the_next_cell_write() {
    let input = common::p1::book(&[("Data", ""), ("Other", "")], "", "");
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.worksheet_by_name("Data")
        .unwrap()
        .merge("A1:B1")
        .unwrap();
    let old = wb
        .worksheet_by_index(1)
        .unwrap()
        .scalar_guard_snapshot()
        .unwrap();
    wb.copy_sheet(SheetRef::Index(0), "Copy", 1).unwrap();
    let mut copy = wb.worksheet_by_index(1).unwrap();
    let at = ooxml_xlsx::CellIndex::parse("B1").unwrap();
    std::assert_matches!(
        copy.scalar_guard_contains(&old, at, false),
        Err(Error::InvalidArgument { .. })
    );
    copy.cell_mut(0, 3).unwrap().set_number(1.0).unwrap();
    let current = copy.scalar_guard_snapshot().unwrap();
    assert!(copy.scalar_guard_contains(&current, at, false).unwrap());
}
