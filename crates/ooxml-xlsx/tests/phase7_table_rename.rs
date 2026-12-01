mod common;

use ooxml_xlsx::{CellRange, CellValue, Table, Workbook};

fn sales_workbook() -> Workbook {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet()
        .unwrap()
        .add_table(Table::new(CellRange::parse("A1:B3").unwrap()).name("Sales"))
        .unwrap();
    wb
}

#[test]
fn table_rename_rewrites_workbook_and_cell_formulas() {
    let mut wb = sales_workbook();
    wb.add_sheet("Report", 1).unwrap();
    let mut report = wb.worksheet_by_name("Report").unwrap();
    report
        .cell_mut(0, 0)
        .unwrap()
        .set_formula_with_result(
            r#"ROWS(Sales)+IF(SUM(Sales[Column1]),1,LEN("Sales[Column1]"))"#,
            CellValue::Number(5.0),
        )
        .unwrap();
    report
        .cell_mut(0, 1)
        .unwrap()
        .set_formula_with_result("1+2", CellValue::Number(3.0))
        .unwrap();
    wb.set_global_defined_name("CountRows", "ROWS(Sales)")
        .unwrap();
    let before = wb.to_bytes().unwrap();
    let report = wb.rename_table("sales", "Revenue").unwrap();
    assert_eq!(report.len(), 2);
    let bytes = wb.to_bytes().unwrap();
    let table = "xl/tables/table1.xml";
    let xml = String::from_utf8(common::part(&bytes, table)).unwrap();
    assert_eq!(
        String::from_utf8(common::part(&before, table))
            .unwrap()
            .replace(r#""Sales""#, r#""Revenue""#),
        xml,
    );
    let formulas = common::p1::calamine_formulas(&bytes);
    assert_eq!(
        formulas["Report"][&(0, 0)],
        r#"ROWS(Revenue)+IF(SUM(Revenue[Column1]),1,LEN("Sales[Column1]"))"#
    );
    assert_eq!(
        common::calamine_cells(&bytes)["Report"][&(0, 1)],
        calamine::Data::Float(3.0)
    );

    let mut reopened = Workbook::from_bytes(bytes).unwrap();
    assert_eq!(
        reopened.global_defined_name_formulas("CountRows").unwrap(),
        ["ROWS(Revenue)"]
    );
    assert_eq!(
        reopened.rename_table("Revenue", "revenue").unwrap().len(),
        2
    );
}

#[test]
fn table_rename_refuses_an_unregistered_reference_atomically() {
    let mut wb = sales_workbook();
    let mut pkg = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    pkg.add_part(
        ooxml_core::PartNameRequest::Exact("xl/addon.xml".into()),
        "application/custom+xml",
        b"<vendor><binding>Sales[Column1]</binding></vendor>".as_slice(),
    )
    .unwrap();
    wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(
        wb.rename_table("Sales", "Revenue"),
        Err(ooxml_xlsx::Error::UnrewritableReference { part, .. }) if part == "xl/addon.xml"
    );
    assert_eq!(before, wb.to_bytes().unwrap());
}

#[test]
fn column_rename_synchronizes_header_and_resolves_local_references() {
    let mut wb = sales_workbook();
    let mut sheet = wb.worksheet().unwrap();
    sheet
        .cell_mut(1, 1)
        .unwrap()
        .set_formula("SUM([@Column1])")
        .unwrap();
    sheet
        .cell_mut(0, 3)
        .unwrap()
        .set_formula("SUM(Sales[Column1])")
        .unwrap();
    let report = wb.rename_table_column("Sales", "Column1", "#New").unwrap();
    assert_eq!(report.len(), 2);

    let bytes = wb.to_bytes().unwrap();
    let table = String::from_utf8(common::part(&bytes, "xl/tables/table1.xml")).unwrap();
    assert!(table.contains(r##"name="#New""##));
    let formulas = common::p1::calamine_formulas(&bytes);
    assert_eq!(formulas["Sheet1"][&(1, 1)], "SUM([@['#New]])");
    assert_eq!(formulas["Sheet1"][&(0, 3)], "SUM(Sales[['#New]])");
    assert_eq!(
        common::calamine_cells(&bytes)["Sheet1"][&(0, 0)],
        calamine::Data::String("#New".into())
    );

    let mut reopened = Workbook::from_bytes(bytes).unwrap();
    let sheet = reopened.worksheet().unwrap();
    assert_eq!(
        sheet.cell(0, 0).unwrap().unwrap().value().unwrap(),
        CellValue::String("#New".into())
    );
}

fn workbook_with_part(wb: &Workbook, part: &str, ct: &str, xml: &str) -> Workbook {
    let mut pkg = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    pkg.add_part(
        ooxml_core::PartNameRequest::Exact(part.into()),
        ct,
        xml.as_bytes(),
    )
    .unwrap();
    Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap()
}

#[test]
fn table_rename_patches_the_pivot_source_and_refuses_model_connections() {
    let sheet_ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let pivot_part = "xl/pivotCache/pivotCacheDefinition1.xml";
    let pivot = format!(
        r#"<pivotCacheDefinition xmlns="{sheet_ns}"><cacheSource type="worksheet"><worksheetSource name='Sales' /></cacheSource></pivotCacheDefinition>"#
    );
    let mut wb = workbook_with_part(
        &sales_workbook(),
        pivot_part,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml",
        &pivot,
    );
    let report = wb.rename_table("Sales", "Revenue").unwrap();
    assert_eq!(report.len(), 1);
    assert_eq!(
        common::part(&wb.to_bytes().unwrap(), pivot_part),
        pivot.replace("'Sales'", "'Revenue'").as_bytes(),
    );

    let connection = format!(
        r#"<connections xmlns="{sheet_ns}"><connection name="WorksheetConnection_Sales"/></connections>"#
    );
    let mut wb = workbook_with_part(
        &sales_workbook(),
        "xl/connections.xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.connections+xml",
        &connection,
    );
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(wb.rename_table("Sales", "Revenue"), Err(ooxml_xlsx::Error::UnrewritableReference { part, .. }) if part == "xl/connections.xml");
    assert_eq!(before, wb.to_bytes().unwrap());
}

#[test]
fn column_rename_observes_header_protection_and_headerless_tables() {
    use ooxml_xlsx::{Error, Format, SheetProtection};
    let mut wb = sales_workbook();
    wb.worksheet()
        .unwrap()
        .protect_sheet(&SheetProtection::new())
        .unwrap();
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(
        wb.rename_table_column("Sales", "Column1", "Quantity"),
        Err(Error::Protected { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), before);

    wb.worksheet()
        .unwrap()
        .cell_mut(0, 0)
        .unwrap()
        .set_format(&Format::new().set_unlocked())
        .unwrap();
    wb.rename_table_column("Sales", "Column1", "Quantity")
        .unwrap();

    let mut no_header = Workbook::new().unwrap();
    let mut ws = no_header.worksheet().unwrap();
    ws.add_table(
        Table::new(CellRange::parse("A1:B3").unwrap())
            .name("Sales")
            .header_row(false),
    )
    .unwrap();
    ws.protect_sheet(&SheetProtection::new()).unwrap();
    let before = no_header.to_bytes().unwrap();
    no_header
        .rename_table_column("Sales", "Column1", "Quantity")
        .unwrap();
    common::assert_l1_except(
        &before,
        &no_header.to_bytes().unwrap(),
        &["xl/tables/table1.xml"],
    );
}

#[cfg(feature = "fault-injection")]
#[test]
fn table_rename_handles_stale_plan_before_mutation() {
    let mut wb = sales_workbook();
    let before = wb.to_bytes().unwrap();
    wb.__inject_fault(ooxml_xlsx::ApplyStep::StaleRegistryPlan, false);
    std::assert_matches!(
        wb.rename_table("Sales", "Revenue"),
        Err(ooxml_xlsx::Error::Core(
            ooxml_core::Error::RegistryRefused {
                reason: ooxml_core::RegistryRefusal::StalePlan,
                ..
            }
        ))
    );
    assert_eq!(wb.to_bytes().unwrap(), before);
    assert!(wb.rename_table("Sales", "Revenue").is_ok());
}

#[test]
fn table_rename_rewrites_registered_range_formulas_without_reserializing_the_sheet() {
    let workbook = sales_workbook();
    let input = workbook.to_bytes().unwrap();
    let name = workbook.worksheet_part();
    let sheet = String::from_utf8(common::part(&input, name)).unwrap();
    let conditional_and_validation = r#"<conditionalFormatting sqref="D1"><cfRule type="expression" priority="1"><formula>ROWS(Sales)&gt;0</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="custom" sqref="D1"><formula1>SUM(Sales[Column1])&gt;0</formula1></dataValidation></dataValidations>"#;
    // Insert before tableParts, following worksheet schema order.
    let sheet = sheet.replacen(
        "<tableParts",
        &format!("{conditional_and_validation}<tableParts"),
        1,
    );
    let input = common::p1::with_part(&input, name, &sheet);
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    let report = workbook.rename_table("Sales", "Revenue").unwrap();
    assert_eq!(report.len(), 2);
    let output = workbook.to_bytes().unwrap();
    common::assert_l1_except(&input, &output, &[name, "xl/tables/table1.xml"]);
    assert_eq!(
        common::part(&output, name),
        sheet.replace("Sales", "Revenue").as_bytes()
    );
}

#[test]
fn column_rename_strips_direct_and_transitive_header_caches() {
    let mut wb = sales_workbook();
    let mut sheet = wb.worksheet().unwrap();
    for (col, formula, value) in [
        (3, "$A$1", CellValue::String("Column1".into())),
        (4, "D1", CellValue::String("Column1".into())),
        (5, "1+2", CellValue::Number(3.0)),
    ] {
        sheet
            .cell_mut(0, col)
            .unwrap()
            .set_formula_with_result(formula, value)
            .unwrap();
    }

    wb.rename_table_column("Sales", "Column1", "Quantity")
        .unwrap();
    let output = wb.to_bytes().unwrap();
    let values = common::calamine_cells(&output);
    let values = &values["Sheet1"];
    assert_eq!(values[&(0, 0)], calamine::Data::String("Quantity".into()));
    assert!(!values.contains_key(&(0, 3)));
    assert!(!values.contains_key(&(0, 4)));
    assert_eq!(values[&(0, 5)], calamine::Data::Float(3.0));

    let mut reopened = Workbook::from_bytes(output.clone()).unwrap();
    let sheet = reopened.worksheet().unwrap();
    for (col, formula) in [(3, "$A$1"), (4, "D1")] {
        let cell = sheet.cell(0, col).unwrap().unwrap();
        assert_eq!(cell.formula().as_deref(), Some(formula));
        assert_eq!(cell.value().unwrap(), CellValue::Empty);
    }
    assert_eq!(reopened.to_bytes().unwrap(), output);
}

#[cfg(feature = "fault-injection")]
#[test]
fn table_rename_faults_poison_on_apply_and_rebuild() {
    for step in [
        ooxml_xlsx::ApplyStep::Registry,
        ooxml_xlsx::ApplyStep::StructuralRebuild,
    ] {
        for panic in [false, true] {
            let mut wb = sales_workbook();
            wb.__inject_fault(step, panic);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wb.rename_table("Sales", "Revenue")
            }));
            if panic {
                assert!(result.is_err());
            } else {
                std::assert_matches!(result.unwrap(), Err(ooxml_xlsx::Error::Poisoned(_)));
            }
            std::assert_matches!(wb.to_bytes(), Err(ooxml_xlsx::Error::Poisoned(_)));
        }
    }
}

#[test]
#[ignore = "set OOXML_XLSX_CORPUS to a POI workbook corpus directory"]
fn rename_every_table_and_column_in_the_local_corpus() {
    use std::collections::BTreeMap;
    use std::io::Cursor;

    use calamine::{Reader, Xlsx};
    use ooxml_core::QName;

    let directory = std::env::var_os("OOXML_XLSX_CORPUS").expect("OOXML_XLSX_CORPUS");
    let mut paths: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("xlsx" | "xlsm")
            )
        })
        .collect();
    paths.sort();
    let mut counts = BTreeMap::<(&str, &str), usize>::new();
    for path in paths {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(mut workbook) = Workbook::from_bytes(bytes.clone()) else {
            continue;
        };
        let sheets: Vec<_> = workbook.worksheet_names().map(str::to_owned).collect();
        for sheet in sheets {
            let Ok(tables) = workbook
                .worksheet_by_name(&sheet)
                .and_then(|mut sheet| sheet.table_nodes())
            else {
                continue;
            };
            for table in tables {
                let Some(table_name) = table
                    .attr(QName::new("", "displayName"))
                    .or_else(|| table.attr(QName::new("", "name")))
                else {
                    continue;
                };
                let mut edits = vec![None];
                if let Some(columns) = table
                    .elements()
                    .find(|child| child.name().local() == "tableColumns")
                {
                    edits.extend(
                        columns
                            .elements()
                            .filter_map(|column| column.attr(QName::new("", "name")).map(Some)),
                    );
                }
                for column in edits {
                    let mut workbook = Workbook::from_bytes(bytes.clone()).unwrap();
                    let baseline = workbook.to_bytes().unwrap();
                    let (kind, expected_table, result) = if let Some(column) = column {
                        (
                            "column",
                            table_name,
                            workbook.rename_table_column(table_name, column, "P7cAuditColumn"),
                        )
                    } else {
                        (
                            "table",
                            "P7cAuditTable",
                            workbook.rename_table(table_name, "P7cAuditTable"),
                        )
                    };
                    match result {
                        Ok(_) => {
                            *counts.entry((kind, "success")).or_default() += 1;
                            let output = workbook.to_bytes().unwrap();
                            let mut reopened = Workbook::from_bytes(output.clone()).unwrap();
                            let mut sheet = reopened.worksheet_by_name(&sheet).unwrap();
                            assert!(
                                sheet
                                    .table_nodes()
                                    .unwrap()
                                    .iter()
                                    .any(|table| table.attr(QName::new("", "displayName"))
                                        == Some(expected_table)),
                                "{path:?} {table_name} {column:?}"
                            );
                            if let Ok(mut reader) = Xlsx::new(Cursor::new(bytes.clone()))
                                && reader.load_tables().is_ok()
                                && reader.table_by_name(table_name).is_ok()
                            {
                                let mut reader = Xlsx::new(Cursor::new(output)).unwrap();
                                reader.load_tables().unwrap();
                                let table = reader.table_by_name(expected_table).unwrap();
                                if column.is_some() {
                                    assert!(
                                        table
                                            .columns()
                                            .iter()
                                            .any(|column| column == "P7cAuditColumn")
                                    );
                                }
                            }
                        }
                        Err(error) => {
                            *counts.entry((kind, error.kind())).or_default() += 1;
                            assert_eq!(
                                workbook.to_bytes().unwrap_or_else(|_| panic!(
                                    "{path:?} {table_name} {column:?}: {error:?}"
                                )),
                                baseline,
                                "{path:?} {table_name} {column:?}: {error:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(
        counts
            .get(&("table", "success"))
            .copied()
            .unwrap_or_default()
            > 0
    );
    assert!(
        counts
            .get(&("column", "success"))
            .copied()
            .unwrap_or_default()
            > 0
    );
    eprintln!("P7c corpus: {counts:?}");
}

#[test]
fn rename_validation_refuses_before_any_edit() {
    use ooxml_xlsx::Error;

    let mut wb = sales_workbook();
    wb.set_global_defined_name("Revenue", "1").unwrap();
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(
        wb.rename_table("Sales", "A1"),
        Err(Error::InvalidTableName { .. })
    );
    std::assert_matches!(
        wb.rename_table("Sales", "Revenue"),
        Err(Error::NameInUse { .. })
    );
    std::assert_matches!(
        wb.rename_table("Unknown", "Other"),
        Err(Error::NoSuchTable(_))
    );
    std::assert_matches!(
        wb.rename_table_column("Sales", "Column1", "column2"),
        Err(Error::DuplicateColumnName(_))
    );
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn protected_header_refuses_an_ambiguous_style_index() {
    use ooxml_xlsx::{Error, Format, SheetProtection};
    let mut wb = sales_workbook();
    let mut sheet = wb.worksheet().unwrap();
    sheet
        .cell_mut(0, 0)
        .unwrap()
        .set_format(&Format::new().set_unlocked())
        .unwrap();
    sheet
        .cell_mut(0, 0)
        .unwrap()
        .set_format(&Format::new().set_bold())
        .unwrap();
    sheet.protect_sheet(&SheetProtection::new()).unwrap();
    let bytes = wb.to_bytes().unwrap();
    let styles = "xl/styles.xml";
    let mut xml = String::from_utf8(common::part(&bytes, styles)).unwrap();
    let tag = xml.find("<cellXfs ").unwrap();
    let children = tag + xml[tag..].find('>').unwrap() + 1;
    // A raw list index would now select the preceding, unlocked format.
    xml.insert_str(children, r#"<vendor:child xmlns:vendor="urn:test"/>"#);
    let mut wb = Workbook::from_bytes(common::p1::with_part(&bytes, styles, &xml)).unwrap();
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(
        wb.rename_table_column("Sales", "Column1", "Quantity"),
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(wb.to_bytes().unwrap(), before);
}

fn workbook_with_table_formula(formula: &str) -> Workbook {
    let mut wb = sales_workbook();
    wb.worksheet()
        .unwrap()
        .cell_mut(1, 1)
        .unwrap()
        .set_formula("SUM([@Column1])")
        .unwrap();
    let bytes = wb.to_bytes().unwrap();
    let part = wb.worksheet_part();
    let sheet = String::from_utf8(common::part(&bytes, part)).unwrap();
    let sheet = sheet.replace("SUM([@Column1])", formula);
    Workbook::from_bytes(common::p1::with_part(&bytes, part, &sheet)).unwrap()
}

#[test]
fn column_rename_preserves_external_qualified_brackets_in_a_local_table() {
    let mut wb = workbook_with_table_formula("SUM([1]!Sales[Column1])+SUM([@Column1])");
    wb.rename_table_column("Sales", "Column1", "Quantity")
        .unwrap();
    let output = wb.to_bytes().unwrap();
    let formulas = common::p1::calamine_formulas(&output);
    assert_eq!(
        formulas["Sheet1"][&(1, 1)],
        "SUM([1]!Sales[Column1])+SUM([@Quantity])"
    );
}

#[test]
fn ambiguous_qualified_table_references_are_refused_atomically() {
    for formula in ["[0]!Sales", "Sheet1!Sales[Column1]"] {
        let mut wb = workbook_with_table_formula(formula);
        let before = wb.to_bytes().unwrap();
        std::assert_matches!(
            wb.rename_table("Sales", "Revenue"),
            Err(ooxml_xlsx::Error::UnrewritableReference { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
    for formula in ["[0]!Sales[Column1]", "Sheet1!Sales[Column1]"] {
        let mut wb = workbook_with_table_formula(formula);
        let before = wb.to_bytes().unwrap();
        std::assert_matches!(
            wb.rename_table_column("Sales", "Column1", "Quantity"),
            Err(ooxml_xlsx::Error::UnrewritableReference { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[test]
fn unparseable_column_reference_reports_the_requested_spelling() {
    let mut wb = workbook_with_table_formula("Sales[#Unknown]");
    let before = wb.to_bytes().unwrap();
    std::assert_matches!(wb.rename_table_column("Sales", "CoLuMn1", "Quantity"),
        Err(ooxml_xlsx::Error::ColumnInUse(column)) if column == "CoLuMn1");
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn table_rename_preserves_literal_labels_in_registered_part_kinds() {
    let chart = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:barChart><c:ser><c:cat><c:strRef><c:f>Sales[Column1]</c:f><c:strCache><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:cat></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
    let cache = r#"<pivotCacheDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cacheFields count="1"><cacheField name="Sales"><sharedItems count="1"><s v="Sales"/></sharedItems></cacheField></cacheFields></pivotCacheDefinition>"#;
    let records = r#"<pivotCacheRecords xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1"><r><s v="Sales"/></r></pivotCacheRecords>"#;
    let drawing = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:sp><xdr:txBody><a:p><a:r><a:t>Sales</a:t></a:r></a:p></xdr:txBody></xdr:sp></xdr:wsDr>"#;
    let chart_ex = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chartData><cx:data id="0"><cx:strDim type="cat"><cx:lvl ptCount="1"><cx:pt idx="0">Sales</cx:pt></cx:lvl></cx:strDim></cx:data></cx:chartData><cx:chart><cx:title><cx:tx><cx:txData><cx:v>Sales</cx:v></cx:txData></cx:tx></cx:title></cx:chart></cx:chartSpace>"#;
    let chart_sheet = r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><headerFooter><oddFooter>Sales</oddFooter></headerFooter></chartsheet>"#;
    let chart_part = "xl/charts/chart1.xml";
    let mut wb = sales_workbook();
    for (path, content_type, xml) in [
        (
            chart_part,
            "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
            chart,
        ),
        (
            "xl/charts/chartEx1.xml",
            "application/vnd.ms-office.chartex+xml",
            chart_ex,
        ),
        (
            "xl/chartsheets/sheet1.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml",
            chart_sheet,
        ),
        (
            "xl/drawings/drawing1.xml",
            "application/vnd.openxmlformats-officedocument.drawing+xml",
            drawing,
        ),
        (
            "xl/pivotCache/pivotCacheDefinition1.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml",
            cache,
        ),
        (
            "xl/pivotCache/pivotCacheRecords1.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheRecords+xml",
            records,
        ),
    ] {
        wb = workbook_with_part(&wb, path, content_type, xml);
    }
    let bytes = wb.to_bytes().unwrap();
    let sheet_part = wb.worksheet_part().to_owned();
    let sheet = String::from_utf8(common::part(&bytes, &sheet_part)).unwrap();
    let sheet = sheet.replace(
        "<tableParts",
        r#"<customSheetViews><customSheetView guid="{00000000-0000-0000-0000-000000000001}"><headerFooter><firstFooter>Sales</firstFooter></headerFooter></customSheetView></customSheetViews><headerFooter><oddHeader>Sales</oddHeader></headerFooter><tableParts"#,
    );
    wb = Workbook::from_bytes(common::p1::with_part(&bytes, &sheet_part, &sheet)).unwrap();

    let before = wb.to_bytes().unwrap();
    let changes = wb.rename_table("Sales", "Revenue").unwrap();
    assert_eq!(changes.len(), 1);
    let after = wb.to_bytes().unwrap();
    common::assert_l1_except(&before, &after, &[chart_part, "xl/tables/table1.xml"]);
    assert_eq!(
        common::part(&after, chart_part),
        chart
            .replace("Sales[Column1]", "Revenue[Column1]")
            .as_bytes()
    );
}

#[test]
fn chart_ex_point_outside_a_string_level_still_refuses_table_rename() {
    let workbook = sales_workbook();
    let chart = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:lvl ptCount="1"><cx:pt idx="0">Sales</cx:pt></cx:lvl></cx:numDim></cx:data></cx:chartData></cx:chartSpace>"#;
    let path = "xl/charts/chartEx1.xml";
    let mut workbook = workbook_with_part(
        &workbook,
        path,
        "application/vnd.ms-office.chartex+xml",
        chart,
    );
    let before = workbook.to_bytes().unwrap();
    std::assert_matches!(
        workbook.rename_table("Sales", "Revenue"),
        Err(ooxml_xlsx::Error::UnrewritableReference { part, .. }) if part == path
    );
    assert_eq!(workbook.to_bytes().unwrap(), before);
}
