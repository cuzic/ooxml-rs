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
    let id = plan
        .add_relationship(
            pkg,
            Some(source),
            &format!("{R}/{rel}"),
            Target::Part(part.into()),
        )
        .unwrap();
    pkg.apply(plan).unwrap();
    id
}

fn cache_book(initial_count: &str) -> Vec<u8> {
    let cells = concat!(
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c>",
        "<c r=\"B1\" t=\"s\"><f>SHEETS()</f><v>0</v></c>",
        "<c r=\"C1\"><f>Data!A1</f><v>5</v></c>",
        "<c r=\"D1\"><f>A1</f><v>5</v></c>",
        "<c r=\"E1\"><f>Local</f><v>5</v></c></row>",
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
            "<c r=\"B1\" t=\"s\"><f>SHEETS()</f><v>0</v></c>",
            "<c r=\"B1\"><f>SHEETS()</f></c>",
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
        for formula in ["SHEETS()", "A1", "Local"] {
            assert!(
                target_text.contains(&format!("<f>{formula}</f></c>")),
                "{target_text}"
            );
        }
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
        "<c:chartSpace xmlns:c='{C}'><c:chart><c:f>Data!$A$1:$A$2</c:f></c:chart></c:chartSpace>"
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
    assert_eq!(report.rewritten.len(), 1);
    assert_eq!(report.rewritten[0].part, chart);
    assert_eq!(
        wb.package().read_part(&chart).unwrap(),
        c.replace("Data!$A$1:$A$2", "'Other Data'!$A$1:$A$2")
            .into_bytes(),
    );
    let output = wb.to_bytes().unwrap();
    for part in [SHEET, DRAWING, CHART, IMAGE] {
        assert_eq!(
            common::part(&output, part),
            common::part(&before, part),
            "{part}"
        );
    }
}

#[test]
fn copied_table_identity_and_references_follow_the_new_name() {
    const TABLE: &str = "xl/tables/table1.xml";
    let cells = "<row r='2'><c r='B2'><f>SUM(Sales[Quantity])</f><v>4</v></c></row>";
    let input = common::p1::book(
        &[("Data", cells)],
        r#"<definedName name="Sales2">Data!$A$1</definedName>"#,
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
    let new_source = source.replace(
        "</worksheet>",
        &format!(
            "<tableParts count='1' xmlns:r='{R}'><tablePart r:id='{id}'/></tableParts></worksheet>"
        ),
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
    let mut results = BTreeMap::new();
    for path in files {
        let input = std::fs::read(&path).unwrap();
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
    eprintln!("worksheet copy corpus: {results:?}");
    assert!(results.get("accepted").copied().unwrap_or_default() > 0);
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

    let source_vml_text = String::from_utf8_lossy(&originals[2]);
    assert!(source_vml_text.contains("_x0000_s1025"));
    let out_vml = String::from_utf8(wb.package().read_part(&vml).unwrap()).unwrap();
    assert!(out_vml.contains("_x0000_s2049"));
    assert!(!out_vml.contains("_x0000_s1025"));
    for (part, bytes) in [&source_thread, &source_comment, &source_vml]
        .into_iter()
        .zip(originals)
    {
        assert_eq!(wb.package().read_part(part).unwrap(), bytes);
    }
}
