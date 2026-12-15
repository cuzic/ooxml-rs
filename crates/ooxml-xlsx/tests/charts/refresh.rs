use super::{
    CHART, CHART_CT, CHART_NS, anchor, assert_sdk_parses, chart_xml, data_book, unchanged_except,
};
use crate::common::{p1::with_part, part};
use ooxml_core::{Package, PartStateKind, QName, XmlDocument};
use ooxml_xlsx::{Chart, ChartType, Error, Series, Workbook};

const CHART2: &str = "xl/charts/chart2.xml";
const C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn definition() -> Chart {
    Chart::new(ChartType::Column)
        .series(
            Series::values("Sheet1!B2:B5")
                .categories("Sheet1!A2:A5")
                .name("Sheet1!B1"),
        )
        .series(Series::values("Sheet1!H2").categories("Sheet1!H2"))
}

fn insert(wb: &mut Workbook) {
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &definition())
        .unwrap();
}

fn edited_cells(wb: &mut Workbook) {
    let mut ws = wb.worksheet().unwrap();
    ws.write_string(1, 0, "a<&\u{1}_x0042_").unwrap();
    ws.write_string(0, 1, "name\u{1}").unwrap();
    ws.write_number(1, 1, 42.0).unwrap();
    ws.cell_mut(1, 7)
        .unwrap()
        .set_iso_date("2026-12-01T12:00:00.000Z")
        .unwrap();
}

fn cache_projection(bytes: &[u8], points: bool) -> String {
    let doc = XmlDocument::parse(bytes).unwrap();
    let source = doc.source();
    let mut spans = Vec::new();
    let mut todo = vec![doc.root()];
    while let Some(node) = todo.pop() {
        if node.name().ns() == CHART_NS && matches!(node.name().local(), "numCache" | "strCache") {
            for child in node.elements().filter(|n| {
                n.name().ns() == CHART_NS && matches!(n.name().local(), "ptCount" | "pt")
            }) {
                let span = child.span().unwrap();
                spans.push((span.start..span.end(), String::new()));
            }
            let span = node.span().unwrap();
            if !points && span.is_self_closing() {
                spans.push((
                    span.open_end - 2..span.open_end,
                    format!("></{}>", node.name().display()),
                ));
            }
        } else {
            todo.extend(node.elements());
        }
    }
    spans.sort_by_key(|(span, _)| span.start);
    let mut out = String::new();
    let mut cursor = 0;
    for (span, replacement) in spans {
        out.push_str(if points {
            &source[span.clone()]
        } else {
            &source[cursor..span.start]
        });
        out.push_str(&replacement);
        cursor = span.end;
    }
    if !points {
        out.push_str(&source[cursor..]);
    }
    out
}

#[test]
fn equals_insertion_in_both_date_systems_and_preserves_other_bytes() {
    for date1904 in [false, true] {
        let mut original = data_book();
        original.set_date1904(date1904).unwrap();
        let baseline = original.to_bytes().unwrap();
        let mut expected = Workbook::from_bytes(baseline.clone()).unwrap();
        edited_cells(&mut expected);
        insert(&mut expected);
        let expected = expected.package().read_part(CHART).unwrap();

        let mut wb = Workbook::from_bytes(baseline).unwrap();
        insert(&mut wb);
        let bytes = wb.to_bytes().unwrap();
        let chart = chart_xml(&wb, CHART)
            .replacen(
                "<c:formatCode>General</c:formatCode>",
                "<c:formatCode>0.00</c:formatCode><!--keep-->",
                1,
            )
            .replacen(
                "<c:pt idx=\"0\"><c:v>10</c:v>",
                "<c:pt idx=\"0\" formatCode=\"0.0\"><c:v>10</c:v>",
                1,
            )
            .replacen(
                "</c:numCache>",
                "<c:extLst><c:ext uri=\"test\"><probe:keep xmlns:probe=\"urn:test\"/></c:ext></c:extLst></c:numCache>",
                1,
            );
        let mut wb = Workbook::from_bytes(with_part(&bytes, CHART, &chart)).unwrap();
        edited_cells(&mut wb);
        let before = Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
        assert_eq!(wb.refresh_chart_caches().unwrap(), 1);
        let after = wb.package().read_part(CHART).unwrap();
        assert_eq!(
            cache_projection(&after, true),
            cache_projection(&expected, true)
        );
        assert_eq!(
            cache_projection(&after, false),
            cache_projection(chart.as_bytes(), false)
        );
        unchanged_except(&before, wb.package(), &[CHART]);
        let xml = std::str::from_utf8(&after).unwrap();
        let numeric = xml
            .split_once("<c:numCache>")
            .unwrap()
            .1
            .split_once("</c:numCache>")
            .unwrap()
            .0;
        assert!(numeric.contains("<c:ptCount val=\"4\"/>"));
        assert!(!numeric.contains("idx=\"3\""), "{numeric}");
        let doc = XmlDocument::parse(&after).unwrap();
        let mut todo = vec![doc.root()];
        let mut decoded = Vec::new();
        while let Some(node) = todo.pop() {
            if node.is(QName::new(CHART_NS, "v")) {
                decoded.push(ooxml_xlsx::__xstring_decode(&node.text()).into_owned());
            }
            todo.extend(node.elements());
        }
        assert!(decoded.iter().any(|p| p == "a<&\u{1}_x0042_"));
        assert!(decoded.iter().any(|p| p == "name\u{1}"));
        assert!(
            decoded
                .iter()
                .any(|p| p == if date1904 { "44895.5" } else { "46357.5" }),
            "{decoded:?}"
        );
        assert_sdk_parses(&wb);
        let bytes = wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
        assert_eq!(wb.refresh_chart_caches().unwrap(), 0);
        assert_eq!(wb.package().state(CHART), Some(PartStateKind::Raw));
        assert_eq!(wb.to_bytes().unwrap(), bytes);
    }
}

#[test]
fn refreshes_chart_sheets_and_skips_unchanged_parts_in_the_same_session() {
    let mut wb = data_book();
    wb.add_chart_sheet("Plot", &definition(), 1).unwrap();
    edited_cells(&mut wb);
    insert(&mut wb);
    let current = chart_xml(&wb, CHART2);
    let state = wb.package().state(CHART2);
    assert_eq!(wb.refresh_chart_caches().unwrap(), 1);
    assert_eq!(wb.package().state(CHART2), state);
    assert_eq!(
        cache_projection(chart_xml(&wb, CHART).as_bytes(), true),
        cache_projection(current.as_bytes(), true),
    );
    assert_eq!(chart_xml(&wb, CHART2), current);
}

#[test]
fn scatter_and_cacheless_references() {
    let mut wb = data_book();
    let chart = Chart::new(ChartType::Scatter)
        .series(Series::values("Sheet1!B2:B4").categories("Sheet1!D2:D4"));
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    let (head, tail) = xml.split_once("<c:numCache>").unwrap();
    let (_, tail) = tail.split_once("</c:numCache>").unwrap();
    let xml = format!("{head}{tail}")
        .replace("c:", "plot:")
        .replace("xmlns:c=", "xmlns:plot=");
    let baseline = with_part(&wb.to_bytes().unwrap(), CHART, &xml);
    let mut wb = Workbook::from_bytes(baseline).unwrap();
    let mut ws = wb.worksheet().unwrap();
    ws.write_number(1, 1, 42.0).unwrap();
    ws.write_number(1, 3, 22.0).unwrap();
    assert_eq!(wb.refresh_chart_caches().unwrap(), 1);
    let expected = xml.replacen("<plot:v>10</plot:v>", "<plot:v>42</plot:v>", 1);
    assert_eq!(chart_xml(&wb, CHART), expected);
}

fn stale_charts() -> Vec<u8> {
    let mut wb = data_book();
    insert(&mut wb);
    wb.add_chart_sheet("Plot", &definition(), 1).unwrap();
    edited_cells(&mut wb);
    wb.to_bytes().unwrap()
}

#[test]
fn unsupported_charts_refuse_the_entire_workbook() {
    let bytes = stale_charts();
    let chart = String::from_utf8(part(&bytes, CHART2)).unwrap();
    let extras = [
        ("externalData", "<c:externalData/>"),
        ("pivotSource", "<c:pivotSource/>"),
        ("filtered series", "<z:filteredBarSeries/>"),
        (
            "data label range cache",
            "<z:datalabelsRange><z:dlblRangeCache/></z:datalabelsRange>",
        ),
        ("multiLvlStrRef", "<c:multiLvlStrRef/>"),
    ];
    let mut cases: Vec<_> = extras
        .into_iter()
        .map(|(reason, extra)| {
            (
                reason,
                chart.replace("</c:chartSpace>", &format!("{extra}</c:chartSpace>")),
            )
        })
        .collect();
    cases.push((
        "cache in AlternateContent",
        chart
            .replacen(
                "<c:numCache>",
                "<m:AlternateContent><m:Choice Requires=\"z\"><c:numCache>",
                1,
            )
            .replacen(
                "</c:numCache>",
                "</c:numCache></m:Choice></m:AlternateContent>",
                1,
            ),
    ));
    for (formula, reason) in [
        ("[1]Sheet1!$A$1", "external workbook reference"),
        ("MyName", "expected a sheet-qualified A1 range"),
        ("Table1[Amount]", "expected a sheet-qualified A1 range"),
        ("Sheet1!$A:$A", "whole-column or whole-row reference"),
        ("Sheet1!$1:$1", "whole-column or whole-row reference"),
        ("#REF!", "expected a sheet-qualified A1 range"),
        (
            "(Sheet1!A1,Sheet1!B2)",
            "expected a sheet-qualified A1 range",
        ),
        ("Missing!A1", "missing worksheet"),
        ("Plot!A1", "reference to a non-worksheet sheet"),
    ] {
        cases.push((
            reason,
            chart.replacen("Sheet1!$B$1</c:f>", &format!("{formula}</c:f>"), 1),
        ));
    }
    for (reason, chart) in cases {
        let chart = chart.replacen(
            "<c:chartSpace ",
            &format!("<c:chartSpace xmlns:z=\"{C15}\" xmlns:m=\"{MC}\" "),
            1,
        );
        let input = with_part(&bytes, CHART2, &chart);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(
            wb.refresh_chart_caches(),
            Err(Error::ChartNotRefreshable { part, reason: actual })
                if part == CHART2 && actual == reason
        );
        assert_eq!(wb.to_bytes().unwrap(), input, "{reason}");
    }
}

#[test]
fn unreadable_chart_refuses_without_writing() {
    let input = with_part(&stale_charts(), CHART2, "<malformed");
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(wb.refresh_chart_caches(), Err(Error::PartNotEditable { part, .. }) if part == CHART2);
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[cfg(feature = "fault-injection")]
#[test]
fn refresh_registry_faults() {
    use ooxml_xlsx::ApplyStep;
    let input = stale_charts();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
    std::assert_matches!(
        wb.refresh_chart_caches(),
        Err(Error::Core(ooxml_core::Error::RegistryRefused {
            reason: ooxml_core::RegistryRefusal::StalePlan,
            ..
        }))
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
    assert_eq!(wb.refresh_chart_caches().unwrap(), 2);

    for panic in [false, true] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        if panic {
            wb.inject_apply_panic(ApplyStep::Registry);
            assert!(
                std::panic::catch_unwind(
                    std::panic::AssertUnwindSafe(|| wb.refresh_chart_caches())
                )
                .is_err()
            );
        } else {
            wb.inject_apply_failure(ApplyStep::Registry);
            std::assert_matches!(wb.refresh_chart_caches(), Err(Error::Poisoned(_)));
        }
        for name in [CHART, CHART2] {
            assert_eq!(wb.package().read_part(name).unwrap(), part(&input, name));
        }
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));
    }
}

#[test]
#[ignore = "needs a local corpus: OOXML_XLSX_CORPUS=<dir>"]
fn corpus_sweep() {
    let dir = std::env::var_os("OOXML_XLSX_CORPUS").expect("OOXML_XLSX_CORPUS");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
        })
        .collect();
    files.sort_unstable();
    let (mut skipped, mut succeeded, mut with_charts, mut changed_parts) = (0, 0, 0, 0);
    let mut refusals = std::collections::BTreeMap::new();
    let mut repacked_on_save = 0;
    for path in files {
        let input = std::fs::read(&path).unwrap();
        let Ok(mut wb) = Workbook::from_bytes(input.clone()) else {
            skipped += 1;
            continue;
        };
        let parts: Vec<_> = wb
            .package()
            .part_names()
            .filter(|name| wb.package().content_type(name) == Some(CHART_CT))
            .map(str::to_owned)
            .collect();
        with_charts += usize::from(!parts.is_empty());
        match wb.refresh_chart_caches() {
            Ok(count) => {
                succeeded += 1;
                changed_parts += count;
                let after = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
                let before = Package::from_bytes(input).unwrap();
                let changed: Vec<_> = parts
                    .iter()
                    .filter(|name| {
                        before.read_part(name).unwrap() != after.package().read_part(name).unwrap()
                    })
                    .map(String::as_str)
                    .collect();
                assert_eq!(count, changed.len(), "{path:?}");
                unchanged_except(&before, after.package(), &changed);
                for name in changed {
                    let old = before.read_part(name).unwrap();
                    let new = after.package().read_part(name).unwrap();
                    assert_eq!(
                        cache_projection(&old, false),
                        cache_projection(&new, false),
                        "{path:?} {name}"
                    );
                    let old_points = cache_projection(&old, true);
                    let new_points = cache_projection(&new, true);
                    let common = old_points
                        .bytes()
                        .zip(new_points.bytes())
                        .take_while(|(a, b)| a == b)
                        .count();
                    let snippet = |text: &str| {
                        text[text.floor_char_boundary(common.saturating_sub(36))..]
                            .chars()
                            .take(150)
                            .collect::<String>()
                    };
                    eprintln!(
                        "changed {:?} {name}: {} -> {}",
                        path.file_name().unwrap(),
                        snippet(&old_points),
                        snippet(&new_points)
                    );
                }
            }
            Err(error) => {
                let key = match &error {
                    Error::ChartNotRefreshable { reason, .. } => reason.clone(),
                    _ => error.kind().into(),
                };
                *refusals.entry(key).or_insert(0) += 1;
                // Package serialization can rewrite ZIP headers on a no-op
                // save. Compare whole archives produced by the same writer.
                let baseline = Workbook::from_bytes(input.clone())
                    .unwrap()
                    .to_bytes()
                    .unwrap();
                repacked_on_save += usize::from(baseline != input);
                let output = wb.to_bytes().unwrap();
                assert!(output == baseline, "{path:?}: {error}");
            }
        }
    }
    eprintln!(
        "succeeded={succeeded} skipped={skipped} with_charts={with_charts} changed_parts={changed_parts} repacked_on_save={repacked_on_save} refusals={refusals:?}"
    );
}

#[test]
fn expands_an_empty_cache_in_its_default_namespace() {
    let xml = format!(
        r#"<chartSpace xmlns="{CHART_NS}"><chart><plotArea><barChart><ser><cat><strRef><f>Sheet1!A2</f><strCache /></strRef></cat></ser></barChart></plotArea></chart></chartSpace>"#
    );
    let input = with_part(&stale_charts(), CHART, &xml);
    // Keep the other chart current so the count isolates the empty cache.
    let current = with_part(&input, CHART2, &xml.replace("<strCache />", "<strCache><ptCount val=\"1\"/><pt idx=\"0\"><v>a&lt;&amp;_x0001__x005F_x0042_</v></pt></strCache>"));
    let mut wb = Workbook::from_bytes(current).unwrap();
    assert_eq!(wb.refresh_chart_caches().unwrap(), 1);
    assert_eq!(chart_xml(&wb, CHART), xml.replace(
        "<strCache />",
        "<strCache ><ptCount val=\"1\"/><pt idx=\"0\"><v>a&lt;&amp;_x0001__x005F_x0042_</v></pt></strCache>",
    ));
}

#[test]
fn ignores_chart_ex_and_literal_data() {
    let input = stale_charts();
    let types = "[Content_Types].xml";
    let xml = String::from_utf8(part(&input, types)).unwrap();
    let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
    let span = doc
        .root()
        .elements()
        .find(|node| node.attr(QName::new("", "PartName")) == Some("/xl/charts/chart2.xml"))
        .unwrap()
        .span()
        .unwrap();
    let mut modified = xml.clone();
    modified.replace_range(
        span.start..span.end(),
        &xml[span.start..span.end()].replace(CHART_CT, "application/vnd.ms-office.chartex+xml"),
    );
    let input = with_part(&input, types, &modified);
    let chartex =
        "<cx:chartSpace xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"/>";
    let input = with_part(&input, CHART2, chartex);
    let xml = format!(
        r#"<c:chartSpace xmlns:c="{CHART_NS}"><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numLit><c:formatCode>0</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>12</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#
    );
    let input = with_part(&input, CHART, &xml);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    assert_eq!(wb.refresh_chart_caches().unwrap(), 0);
    assert_eq!(wb.package().state(CHART), Some(PartStateKind::Raw));
    assert_eq!(wb.package().state(CHART2), Some(PartStateKind::Raw));
    assert_eq!(wb.to_bytes().unwrap(), input);
}
