//! Worksheet charts (ADR-0017 §7.1, P5e-1).

mod common;

use std::collections::HashSet;

use ooxml_core::{Package, QName, RawNode, XmlDocument};
use ooxml_schema::dml;
use ooxml_xlsx::{
    Anchor, CellIndex, CellValue, Chart, ChartMarker, ChartType, DataLabels, Error, LegendPosition,
    Series, Size, Stacking, Workbook,
};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const DRAWING: &str = "xl/drawings/drawing1.xml";
const CHART: &str = "xl/charts/chart1.xml";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const CHART_CT: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";

fn at(a1: &str) -> CellIndex {
    CellIndex::parse(a1).unwrap()
}

fn anchor() -> Anchor {
    Anchor::two_cell(at("D2"), at("H12"))
}

/// Sheet1 with chart-friendly data:
///
/// ```text
/// A1="Cat"  B1="Values" C1="More"  D1="Nums"
/// A2="a"    B2=10       C2=1       D2=1
/// A3="b"    B3=20       C3=2       D3=2
/// A4="c"    B4=30       C4=3       D4=3
/// E2: formula `B2*2` with cached 20, E3: `B3*2` stripped to uncached,
/// F2=TRUE, G2=#DIV/0!, H2 a t="d" date.
/// ```
fn data_book() -> Workbook {
    let mut wb = Workbook::new().unwrap();
    let mut ws = wb.worksheet().unwrap();
    for (col, text) in ["Cat", "Values", "More", "Nums"].into_iter().enumerate() {
        ws.write_string(0, col as u32, text).unwrap();
    }
    for (row, (cat, b, c)) in [("a", 10.0, 1.0), ("b", 20.0, 2.0), ("c", 30.0, 3.0)]
        .into_iter()
        .enumerate()
    {
        let row = row as u32 + 1;
        ws.write_string(row, 0, cat).unwrap();
        ws.write_number(row, 1, b).unwrap();
        ws.write_number(row, 2, c).unwrap();
        ws.write_number(row, 3, b / 10.0).unwrap();
    }
    ws.cell_mut(1, 4)
        .unwrap()
        .set_formula_with_result("B2*2", CellValue::Number(20.0))
        .unwrap();
    ws.cell_mut(2, 4)
        .unwrap()
        .set_formula_with_result("B3*2", CellValue::Number(40.0))
        .unwrap();
    // Touching B3 strips E3's cache (the Phase1 path of ADR-0017 §7.1).
    ws.write_number(2, 1, 20.0).unwrap();
    ws.cell_mut(1, 5).unwrap().set_bool(true).unwrap();
    ws.cell_mut(1, 6).unwrap().set_error("#DIV/0!").unwrap();
    ws.cell_mut(1, 7)
        .unwrap()
        .set_iso_date("2024-01-15T00:00:00.000Z")
        .unwrap();
    wb
}

fn chart_xml(wb: &Workbook, part: &str) -> String {
    String::from_utf8(wb.package().read_part(part).unwrap()).unwrap()
}

fn drawing_xml(wb: &Workbook) -> String {
    chart_xml(wb, DRAWING)
}

fn unchanged_except(before: &Package, after: &Package, allowed: &[&str]) {
    for name in before.part_names().chain(after.part_names()) {
        if !allowed.contains(&name) {
            assert_eq!(
                before.read_part(name).unwrap(),
                after.read_part(name).unwrap(),
                "{name}"
            );
        }
    }
}

/// Parses both parts with the independent `ooxmlsdk` model.
fn assert_sdk_parses(wb: &Workbook) {
    use ooxmlsdk::sdk::SdkType as _;
    for part in wb
        .package()
        .part_names()
        .filter(|part| wb.package().content_type(part) == Some(CHART_CT))
        .collect::<Vec<_>>()
    {
        ooxmlsdk::schemas::schemas_openxmlformats_org_drawingml_2006_chart::ChartSpace::from_bytes(
            &wb.package().read_part(part).unwrap(),
        )
        .unwrap_or_else(|error| panic!("{part}: {error}"));
    }
    ooxmlsdk::schemas::schemas_openxmlformats_org_drawingml_2006_spreadsheet_drawing::WorksheetDrawing::from_bytes(
        &wb.package().read_part(DRAWING).unwrap(),
    )
    .unwrap();
}

/// Every written `c:f` lexes and parses with the Phase1 formula machinery.
fn assert_refs_lex(wb: &Workbook) {
    let parts: Vec<String> = wb
        .package()
        .part_names()
        .filter(|part| wb.package().content_type(part) == Some(CHART_CT))
        .map(str::to_owned)
        .collect();
    assert_refs_lex_in(wb, &parts);
}

fn assert_refs_lex_in(wb: &Workbook, parts: &[String]) {
    for part in parts {
        let doc = XmlDocument::parse(&wb.package().read_part(part).unwrap()).unwrap();
        let mut nodes = vec![doc.root()];
        while let Some(node) = nodes.pop() {
            nodes.extend(node.elements());
            if node.is(QName::new(CHART_NS, "f")) {
                assert!(
                    ooxml_xlsx::__formula_parses(&node.text()),
                    "{}: {:?}",
                    part,
                    node.text()
                );
            }
        }
    }
}

/// Structural comparison against rust_xlsxwriter's output: element names
/// (namespace-aware), order, attributes and leaf text. Relationship, shape
/// and axis ids are normalized. The explicit Excel defaults are checked
/// separately by `validate_chart` and `validate_labels`.
fn assert_same_structure(ours: &str, rx: &str) {
    let (a, b) = (
        XmlDocument::parse(ours.as_bytes()).unwrap(),
        XmlDocument::parse(rx.as_bytes()).unwrap(),
    );
    assert_same_nodes(a.root(), b.root());
}

fn assert_same_nodes(a: &RawNode, b: &RawNode) {
    fn normalized(node: &RawNode) -> Vec<((String, String), String)> {
        let mut attrs: Vec<_> = node
            .attrs()
            .iter()
            .filter(|attr| {
                // Namespace declarations place no content: only the expanded
                // names (compared above) matter.
                attr.name().ns() != "http://www.w3.org/2000/xmlns/"
                    // r:id / r:embed targets and allocated shape ids.
                    && attr.name().ns()
                        != "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
                    && !(node.is(QName::new(XDR, "cNvPr"))
                        && matches!(attr.name().local(), "id" | "name"))
            })
            .map(|attr| {
                (
                    (attr.name().ns().to_owned(), attr.name().local().to_owned()),
                    attr.value().to_owned(),
                )
            })
            .collect();
        attrs.sort();
        attrs
    }

    fn walk(a: &RawNode, b: &RawNode, path: &str) {
        assert_eq!(
            (a.name().ns(), a.name().local()),
            (b.name().ns(), b.name().local()),
            "{path}"
        );
        assert_eq!(normalized(a), normalized(b), "{path} attributes");
        let ac: Vec<_> = a
            .elements()
            .filter(|node| !explicit_excel_default(a, node))
            .collect();
        let mut bc: Vec<_> = b.elements().collect();
        // RX writes the scatter marker before the series shape properties.
        if b.is(QName::new(CHART_NS, "ser"))
            && child(b, CHART_NS, "xVal").is_some()
            && let Some(marker) = bc.windows(2).position(|pair| {
                pair[0].is(QName::new(CHART_NS, "marker"))
                    && pair[1].is(QName::new(CHART_NS, "spPr"))
            })
        {
            bc.swap(marker, marker + 1);
        }
        assert_eq!(ac.len(), bc.len(), "{path}: child count");
        if ac.is_empty() {
            assert_eq!(a.text(), b.text(), "{path}: text");
        }
        for (i, (x, y)) in ac.iter().zip(&bc).enumerate() {
            walk(x, y, &format!("{path}/{}[{i}]", x.name().local()));
        }
    }

    walk(a, b, "#");
}

fn explicit_excel_default(parent: &RawNode, node: &RawNode) -> bool {
    if parent.name().ns() != CHART_NS || node.name().ns() != CHART_NS {
        return false;
    }
    let val = node.attr(QName::new("", "val"));
    let zero = val == Some("0");
    match (parent.name().local(), node.name().local()) {
        ("catAx" | "valAx", "delete") | ("title" | "legend", "overlay") => zero,
        ("catAx" | "valAx", "majorTickMark") => val == Some("out"),
        ("catAx" | "valAx", "minorTickMark") => val == Some("none"),
        ("barChart" | "lineChart" | "areaChart" | "scatterChart", "varyColors") => zero,
        ("barChart" | "lineChart" | "areaChart" | "pieChart" | "scatterChart", "dLbls") => true,
        ("dLbls", name) => zero && LABEL_FLAGS.contains(&name),
        _ => false,
    }
}

fn rx_part(bytes: &[u8], part: &str) -> String {
    let pkg = Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(part).unwrap()).unwrap()
}

/// The same data block as [`data_book`], written through rust_xlsxwriter.
fn rx_data(ws: &mut rust_xlsxwriter::Worksheet) {
    for (col, text) in ["Cat", "Values", "More", "Nums"].into_iter().enumerate() {
        ws.write_string(0, col as u16, text).unwrap();
    }
    for (row, (cat, b, c)) in [("a", 10.0, 1.0), ("b", 20.0, 2.0), ("c", 30.0, 3.0)]
        .into_iter()
        .enumerate()
    {
        let row = row as u32 + 1;
        ws.write_string(row, 0, cat).unwrap();
        ws.write_number(row, 1, b).unwrap();
        ws.write_number(row, 2, c).unwrap();
        ws.write_number(row, 3, b / 10.0).unwrap();
    }
}

fn rx_book(
    kind: rust_xlsxwriter::ChartType,
    build: impl FnOnce(&mut rust_xlsxwriter::Chart),
) -> Vec<u8> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let ws = workbook.add_worksheet();
    rx_data(ws);
    let mut chart = rust_xlsxwriter::Chart::new(kind);
    build(&mut chart);
    ws.insert_chart(0, 3, &chart).unwrap();
    workbook.save_to_buffer().unwrap()
}

/// Compares the `graphicFrame` subtrees of two drawings. Anchor
/// coordinates and `editAs` are caller input (asserted separately); the
/// frame structure must match rust_xlsxwriter's.
fn assert_same_frame(ours: &str, rx: &str) {
    fn find_frame(doc: &XmlDocument) -> &RawNode {
        let mut nodes = vec![doc.root()];
        while let Some(node) = nodes.pop() {
            nodes.extend(node.elements());
            if node.is(QName::new(XDR, "graphicFrame")) {
                return node;
            }
        }
        panic!("no graphicFrame")
    }
    let (a, b) = (
        XmlDocument::parse(ours.as_bytes()).unwrap(),
        XmlDocument::parse(rx.as_bytes()).unwrap(),
    );
    assert_same_nodes(find_frame(&a), find_frame(&b));
}

/// Inserts `chart` into [`data_book`] and compares the chart part and the
/// `graphicFrame` structurally against rust_xlsxwriter's equivalent.
fn compare_with_rx(
    kind: rust_xlsxwriter::ChartType,
    chart: &Chart,
    build: impl FnOnce(&mut rust_xlsxwriter::Chart),
) {
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), chart)
        .unwrap();
    let expected = rx_book(kind, build);
    assert_same_structure(&chart_xml(&wb, CHART), &rx_part(&expected, CHART));
    assert_same_frame(&drawing_xml(&wb), &rx_part(&expected, DRAWING));
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

fn child<'a>(node: &'a RawNode, ns: &'static str, local: &'static str) -> Option<&'a RawNode> {
    node.elements()
        .find(|child| child.is(QName::new(ns, local)))
}

// These children are not exposed by the generated chart views.
fn assert_non_overlay(raw: &RawNode) {
    let overlay = child(raw, CHART_NS, "overlay").expect("missing overlay");
    assert_eq!(overlay.attr(QName::new("", "val")), Some("0"));
}

/// A title's paragraph text through the untyped `c:rich` subtree (`c:rich`
/// cannot join the allowlist: `a:CT_TextBody` is taken by `a:txBody`).
fn title_text(title: &dml::TitleView<'_>) -> String {
    assert_non_overlay(title.raw());
    let tx = child(title.raw(), CHART_NS, "tx").unwrap();
    let rich = child(tx, CHART_NS, "rich").unwrap();
    let p = child(rich, A, "p").unwrap();
    let r = child(p, A, "r").unwrap();
    child(r, A, "t").unwrap().text().into_owned()
}

struct ExpectSer {
    val_f: &'static str,
    val: Vec<Option<&'static str>>,
    cat: Option<(bool, &'static str, Vec<Option<&'static str>>)>,
    name_ref: Option<(&'static str, Vec<Option<&'static str>>)>,
    name_literal: Option<&'static str>,
    marker: Option<Option<&'static str>>,
    labels: Option<Vec<&'static str>>,
}

struct Expect {
    title: Option<&'static str>,
    legend: Option<&'static str>,
    grouping: Option<&'static str>,
    /// Axes in document order: (is value axis, title).
    axes: Vec<(bool, Option<&'static str>)>,
    numfmt: &'static str,
    series: Vec<ExpectSer>,
}

const LABEL_FLAGS: [&str; 6] = [
    "showLegendKey",
    "showVal",
    "showCatName",
    "showSerName",
    "showPercent",
    "showBubbleSize",
];

fn validate_labels(labels: dml::DataLabelsView<'_>, shown: &[&str]) {
    let actual: Vec<_> = labels
        .raw()
        .elements()
        .map(|node| (node.name().local(), node.attr(QName::new("", "val"))))
        .collect();
    assert_eq!(
        actual,
        LABEL_FLAGS.map(|name| (name, Some(if shown.contains(&name) { "1" } else { "0" }))),
    );
    let flags = [
        labels.show_legend_key_iter().next().unwrap().val().unwrap(),
        labels.show_value_iter().next().unwrap().val().unwrap(),
        labels.show_category_name_iter().next().unwrap().val().unwrap(),
        labels.show_series_name_iter().next().unwrap().val().unwrap(),
        labels.show_percent_iter().next().unwrap().val().unwrap(),
        labels.show_bubble_size_iter().next().unwrap().val().unwrap(),
    ];
    for (name, value) in LABEL_FLAGS.into_iter().zip(flags) {
        assert_eq!(value, shown.contains(&name), "{name}");
    }
}

/// Validates a created chart through the allowlist's typed views: the
/// chart/plot/type spine, every series' references and caches (missing
/// points included), markers, labels, axes, legend and print settings.
fn assert_chart_schema_order(node: &RawNode) {
    // Child sequences from dml-chart.xsd. Both axis types start with EG_AxShared.
    const AX_SHARED: &str = "axId scaling delete axPos majorGridlines minorGridlines title
                             numFmt majorTickMark minorTickMark tickLblPos spPr txPr crossAx
                             crosses crossesAt";
    let (prefix, sequence) = match node.name().local() {
        "title" => ("", "tx layout overlay spPr txPr extLst"),
        "legend" => ("", "legendPos legendEntry layout overlay spPr txPr extLst"),
        "catAx" => (
            AX_SHARED,
            "auto lblAlgn lblOffset tickLblSkip tickMarkSkip noMultiLvlLbl extLst",
        ),
        "valAx" => (AX_SHARED, "crossBetween majorUnit minorUnit dispUnits extLst"),
        _ => {
            for child in node.elements().filter(|child| child.name().ns() == CHART_NS) {
                assert_chart_schema_order(child);
            }
            return;
        }
    };
    let mut allowed = prefix
        .split_whitespace()
        .chain(sequence.split_whitespace())
        .peekable();
    for child in node.elements() {
        let name = child.name().local();
        while allowed.peek().is_some_and(|&expected| expected != name) {
            allowed.next();
        }
        assert!(
            child.name().ns() == CHART_NS && allowed.peek().is_some(),
            "{}: {name} is out of schema order",
            node.name().local(),
        );
        if name != "legendEntry" {
            allowed.next();
        }
        assert_chart_schema_order(child);
    }
}

fn validate_chart(xml: &str, ty: ChartType, exp: &Expect) {
    let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
    let space = dml::ChartSpaceView(ooxml_core::Lens::root(doc.root()).unwrap());
    assert_eq!(space.editing_language().unwrap().val(), Some("en-US"));
    let chart = space.chart().unwrap();
    assert_chart_schema_order(chart.raw());
    match exp.title {
        Some(title) => assert_eq!(title_text(&chart.title().unwrap()), title),
        None => assert!(chart.title().is_none()),
    }
    let area = chart.plot_area().unwrap();
    assert!(area.layout().is_some());
    let series_count = match ty {
        ChartType::Bar | ChartType::Column => {
            let charts: Vec<_> = area.bar_chart_iter().collect();
            assert_eq!(charts.len(), 1);
            let bar = &charts[0];
            assert!(!bar.vary_colors().unwrap().val().unwrap());
            validate_labels(bar.data_labels().unwrap(), &[]);
            let dir = bar.bar_direction().unwrap();
            assert_eq!(
                dir.raw().attr(QName::new("", "val")),
                Some(if ty == ChartType::Bar { "bar" } else { "col" })
            );
            assert_eq!(
                bar.bar_grouping()
                    .unwrap()
                    .raw()
                    .attr(QName::new("", "val")),
                Some(exp.grouping.unwrap())
            );
            assert_eq!(bar.axis_id_iter().count(), 2);
            let sers: Vec<_> = bar.bar_chart_series_iter().collect();
            for (index, (ser, expected)) in sers.iter().zip(&exp.series).enumerate() {
                validate_series(ser.raw(), index, expected, false);
            }
            sers.len()
        }
        ChartType::Line => {
            let charts: Vec<_> = area.line_chart_iter().collect();
            assert_eq!(charts.len(), 1);
            let line = &charts[0];
            assert!(!line.vary_colors().unwrap().val().unwrap());
            validate_labels(line.data_labels().unwrap(), &[]);
            assert_eq!(
                line.grouping().unwrap().raw().attr(QName::new("", "val")),
                Some(exp.grouping.unwrap())
            );
            assert!(line.show_marker().unwrap().val().unwrap());
            assert_eq!(line.axis_id_iter().count(), 2);
            let sers: Vec<_> = line.line_chart_series_iter().collect();
            for (index, (ser, expected)) in sers.iter().zip(&exp.series).enumerate() {
                validate_series(ser.raw(), index, expected, false);
            }
            sers.len()
        }
        ChartType::Area => {
            let charts: Vec<_> = area.area_chart_iter().collect();
            assert_eq!(charts.len(), 1);
            let chart = &charts[0];
            assert!(!chart.vary_colors().unwrap().val().unwrap());
            validate_labels(chart.data_labels().unwrap(), &[]);
            assert_eq!(
                chart.grouping().unwrap().raw().attr(QName::new("", "val")),
                Some(exp.grouping.unwrap())
            );
            assert_eq!(chart.axis_id_iter().count(), 2);
            let sers: Vec<_> = chart.area_chart_series_iter().collect();
            for (index, (ser, expected)) in sers.iter().zip(&exp.series).enumerate() {
                validate_series(ser.raw(), index, expected, false);
            }
            sers.len()
        }
        ChartType::Pie => {
            let charts: Vec<_> = area.pie_chart_iter().collect();
            assert_eq!(charts.len(), 1);
            let pie = &charts[0];
            let vary_colors = pie.vary_colors().unwrap();
            assert!(vary_colors.val().unwrap());
            assert_eq!(vary_colors.raw().attr(dml::VaryColors::ATTR_VAL), Some("1"));
            validate_labels(pie.data_labels().unwrap(), &[]);
            assert!(pie.first_slice_angle().is_some());
            let sers: Vec<_> = pie.pie_chart_series_iter().collect();
            for (index, (ser, expected)) in sers.iter().zip(&exp.series).enumerate() {
                validate_series(ser.raw(), index, expected, false);
            }
            sers.len()
        }
        ChartType::Scatter => {
            let charts: Vec<_> = area.scatter_chart_iter().collect();
            assert_eq!(charts.len(), 1);
            let scatter = &charts[0];
            assert!(!scatter.vary_colors().unwrap().val().unwrap());
            validate_labels(scatter.data_labels().unwrap(), &[]);
            assert_eq!(
                scatter
                    .scatter_style()
                    .unwrap()
                    .raw()
                    .attr(QName::new("", "val")),
                Some("lineMarker")
            );
            assert_eq!(scatter.axis_id_iter().count(), 2);
            let sers: Vec<_> = scatter.scatter_chart_series_iter().collect();
            for (index, (ser, expected)) in sers.iter().zip(&exp.series).enumerate() {
                validate_series(ser.raw(), index, expected, true);
            }
            sers.len()
        }
        _ => unreachable!("validator covers the six chart types"),
    };
    assert_eq!(series_count, exp.series.len());
    let cats: Vec<_> = area.category_axis_iter().collect();
    let vals: Vec<_> = area.value_axis_iter().collect();
    assert_eq!(cats.len() + vals.len(), exp.axes.len());
    for delete in cats
        .iter()
        .map(dml::CategoryAxisView::delete)
        .chain(vals.iter().map(dml::ValueAxisView::delete))
    {
        assert!(!delete.unwrap().val().unwrap());
    }
    // Axes interleave by document order; our templates write cat axes first.
    let mut ordered: Vec<(bool, &RawNode)> = cats
        .iter()
        .map(|ax| (false, ax.raw()))
        .chain(vals.iter().map(|ax| (true, ax.raw())))
        .collect();
    ordered.sort_by_key(|(_, raw)| raw.span().unwrap().start);
    for ((is_val, raw), (expected_val, title)) in ordered.iter().zip(&exp.axes) {
        assert_eq!(is_val, expected_val);
        for (name, value) in [("majorTickMark", "out"), ("minorTickMark", "none")] {
            let tick = child(raw, CHART_NS, name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(tick.attr(QName::new("", "val")), Some(value), "{name}");
        }
        let title_view = if *is_val {
            dml::ValueAxisView(ooxml_core::Lens::root(raw).unwrap()).title()
        } else {
            dml::CategoryAxisView(ooxml_core::Lens::root(raw).unwrap()).title()
        };
        match title {
            Some(text) => assert_eq!(title_text(&title_view.unwrap()), *text),
            None => assert!(title_view.is_none()),
        }
        if *is_val {
            let axis = dml::ValueAxisView(ooxml_core::Lens::root(raw).unwrap());
            let numfmt = axis.numbering_format().unwrap();
            assert_eq!(numfmt.format_code(), Some(exp.numfmt));
            assert_eq!(numfmt.source_linked().unwrap(), Some(true));
        }
    }
    match exp.legend {
        Some(pos) => {
            let legend = chart.legend().unwrap();
            assert_non_overlay(legend.raw());
            assert_eq!(
                legend
                    .legend_position()
                    .unwrap()
                    .raw()
                    .attr(QName::new("", "val")),
                Some(pos)
            );
            // Only pie legends carry the txPr (rust_xlsxwriter parity).
            assert_eq!(
                child(legend.raw(), CHART_NS, "txPr").is_some(),
                ty == ChartType::Pie
            );
        }
        None => assert!(chart.legend().is_none()),
    }
    assert!(chart.plot_visible_only().unwrap().val().unwrap());
    let print = space.print_settings().unwrap();
    assert!(print.header_footer().is_some());
    assert!(print.page_margins().is_some());
    assert!(print.page_setup().is_some());
}

fn str_points(cache: &dml::StringCacheView<'_>) -> Vec<Option<String>> {
    cache
        .string_point_iter()
        .map(|pt| pt.numeric_value().map(|v| v.text().into_owned()))
        .collect()
}

fn num_points(cache: &dml::NumberingCacheView<'_>) -> Vec<Option<String>> {
    cache
        .numeric_point_iter()
        .map(|pt| pt.numeric_value().map(|v| v.text().into_owned()))
        .collect()
}

/// The written points carry the expected values in order, and `ptCount`
/// covers the whole range including missing points.
fn check_points(written: &[Option<String>], count: &Option<u32>, expected: &[Option<&str>]) {
    assert_eq!(
        written.len(),
        expected.iter().filter(|pt| pt.is_some()).count()
    );
    let mut written = written.iter();
    for text in expected.iter().flatten() {
        assert_eq!(written.next().unwrap().as_deref(), Some(*text));
    }
    assert_eq!(*count, Some(expected.len() as u32));
}

fn validate_series(raw: &RawNode, index: usize, expected: &ExpectSer, scatter: bool) {
    let position = index.to_string();
    for local in ["idx", "order"] {
        let node = child(raw, CHART_NS, local).unwrap();
        assert_eq!(node.attr(QName::new("", "val")), Some(position.as_str()));
    }
    match &expected.name_ref {
        Some((formula, cache)) => {
            let tx = dml::SeriesTextView(
                ooxml_core::Lens::root(child(raw, CHART_NS, "tx").unwrap()).unwrap(),
            );
            let str_ref = tx.string_reference().unwrap();
            assert_eq!(str_ref.formula().unwrap().text().as_ref(), *formula);
            check_points(
                &str_points(&str_ref.string_cache().unwrap()),
                &str_ref
                    .string_cache()
                    .unwrap()
                    .point_count()
                    .unwrap()
                    .val()
                    .unwrap(),
                cache,
            );
        }
        None => match expected.name_literal {
            Some(name) => {
                let tx = dml::SeriesTextView(
                    ooxml_core::Lens::root(child(raw, CHART_NS, "tx").unwrap()).unwrap(),
                );
                assert!(tx.string_reference().is_none());
                assert_eq!(tx.numeric_value().unwrap().text(), name);
            }
            None => assert!(child(raw, CHART_NS, "tx").is_none()),
        },
    }
    match &expected.marker {
        Some(symbol) => {
            let marker = child(raw, CHART_NS, "marker").unwrap();
            let symbol_view = dml::MarkerView(ooxml_core::Lens::root(marker).unwrap()).symbol();
            match symbol {
                Some(symbol) => assert_eq!(
                    symbol_view.unwrap().raw().attr(QName::new("", "val")),
                    Some(*symbol)
                ),
                None => assert!(symbol_view.is_none()),
            }
        }
        None => assert!(child(raw, CHART_NS, "marker").is_none()),
    }
    match &expected.labels {
        Some(flags) => {
            let labels = child(raw, CHART_NS, "dLbls").unwrap();
            validate_labels(
                dml::DataLabelsView(ooxml_core::Lens::root(labels).unwrap()),
                flags,
            );
        }
        None => assert!(child(raw, CHART_NS, "dLbls").is_none()),
    }
    match &expected.cat {
        Some((numeric, formula, cache)) => {
            let cat = child(raw, CHART_NS, if scatter { "xVal" } else { "cat" }).unwrap();
            if *numeric || scatter {
                let num_ref = child(cat, CHART_NS, "numRef").unwrap();
                assert!(child(cat, CHART_NS, "strRef").is_none());
                let view = dml::NumberReferenceView(ooxml_core::Lens::root(num_ref).unwrap());
                assert_eq!(view.formula().unwrap().text().as_ref(), *formula);
                assert_eq!(
                    view.numbering_cache()
                        .unwrap()
                        .format_code()
                        .unwrap()
                        .text(),
                    "General"
                );
                check_points(
                    &num_points(&view.numbering_cache().unwrap()),
                    &view
                        .numbering_cache()
                        .unwrap()
                        .point_count()
                        .unwrap()
                        .val()
                        .unwrap(),
                    cache,
                );
            } else {
                let str_ref = child(cat, CHART_NS, "strRef").unwrap();
                assert!(child(cat, CHART_NS, "numRef").is_none());
                let view = dml::StringReferenceView(ooxml_core::Lens::root(str_ref).unwrap());
                assert_eq!(view.formula().unwrap().text().as_ref(), *formula);
                check_points(
                    &str_points(&view.string_cache().unwrap()),
                    &view
                        .string_cache()
                        .unwrap()
                        .point_count()
                        .unwrap()
                        .val()
                        .unwrap(),
                    cache,
                );
            }
        }
        None => assert!(child(raw, CHART_NS, if scatter { "xVal" } else { "cat" }).is_none()),
    }
    let val = child(raw, CHART_NS, if scatter { "yVal" } else { "val" }).unwrap();
    let num_ref = child(val, CHART_NS, "numRef").unwrap();
    let view = dml::NumberReferenceView(ooxml_core::Lens::root(num_ref).unwrap());
    assert_eq!(view.formula().unwrap().text(), expected.val_f);
    check_points(
        &num_points(&view.numbering_cache().unwrap()),
        &view
            .numbering_cache()
            .unwrap()
            .point_count()
            .unwrap()
            .val()
            .unwrap(),
        &expected.val,
    );
}

fn full_series() -> Series {
    Series::values("Sheet1!$B$2:$B$4")
        .categories("Sheet1!$A$2:$A$4")
        .name("Sheet1!$B$1")
}

fn full_expect() -> ExpectSer {
    ExpectSer {
        val_f: "Sheet1!$B$2:$B$4",
        val: vec![Some("10"), Some("20"), Some("30")],
        cat: Some((
            false,
            "Sheet1!$A$2:$A$4",
            vec![Some("a"), Some("b"), Some("c")],
        )),
        name_ref: Some(("Sheet1!$B$1", vec![Some("Values")])),
        name_literal: None,
        marker: None,
        labels: None,
    }
}

#[test]
fn column_matches_rx_and_validates() {
    let chart = Chart::new(ChartType::Column)
        .series(full_series())
        .title("Sales")
        .legend_position(LegendPosition::Bottom)
        .x_axis_title("Categories")
        .y_axis_title("Amount");
    // Deliberate deviation: rust_xlsxwriter omits the y-axis title
    // rotation on column charts only (its initializer lacks the flag);
    // ours rotates like every other type so the title renders vertically.
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let ours = chart_xml(&wb, CHART);
    assert_eq!(ours.matches("rot=\"-5400000\"").count(), 1);
    let expected = rx_book(rust_xlsxwriter::ChartType::Column, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$A$2:$A$4")
            .set_name("Sheet1!$B$1");
        rx.title().set_name("Sales");
        rx.legend()
            .set_position(rust_xlsxwriter::ChartLegendPosition::Bottom);
        rx.x_axis().set_name("Categories");
        rx.y_axis().set_name("Amount");
    });
    assert_same_structure(
        &ours.replace(" rot=\"-5400000\" vert=\"horz\"", ""),
        &rx_part(&expected, CHART),
    );
    assert_same_frame(&drawing_xml(&wb), &rx_part(&expected, DRAWING));
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
    validate_chart(
        &ours,
        ChartType::Column,
        &Expect {
            title: Some("Sales"),
            legend: Some("b"),
            grouping: Some("clustered"),
            axes: vec![(false, Some("Categories")), (true, Some("Amount"))],
            numfmt: "General",
            series: vec![full_expect()],
        },
    );
}

#[test]
fn bar_matches_rx_and_validates() {
    // Bars swap the axes: the x title lands on the value axis.
    let chart = Chart::new(ChartType::Bar)
        .series(full_series())
        .title("Sales")
        .x_axis_title("Amount")
        .y_axis_title("Categories");
    compare_with_rx(rust_xlsxwriter::ChartType::Bar, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$A$2:$A$4")
            .set_name("Sheet1!$B$1");
        rx.title().set_name("Sales");
        rx.x_axis().set_name("Amount");
        rx.y_axis().set_name("Categories");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Bar,
        &Expect {
            title: Some("Sales"),
            legend: Some("r"),
            grouping: Some("clustered"),
            axes: vec![(false, Some("Categories")), (true, Some("Amount"))],
            numfmt: "General",
            series: vec![full_expect()],
        },
    );
}

#[test]
fn line_matches_rx_and_validates() {
    let chart = Chart::new(ChartType::Line)
        .series(
            Series::values("Sheet1!$B$2:$B$4")
                .categories("Sheet1!$A$2:$A$4")
                .marker(ChartMarker::Circle)
                .data_labels(DataLabels::new().value()),
        )
        .title("Sales")
        .x_axis_title("Categories")
        .y_axis_title("Amount");
    compare_with_rx(rust_xlsxwriter::ChartType::Line, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$A$2:$A$4")
            .set_marker(
                rust_xlsxwriter::ChartMarker::new()
                    .set_type(rust_xlsxwriter::ChartMarkerType::Circle),
            )
            .set_data_label(&rust_xlsxwriter::ChartDataLabel::new().show_value().clone());
        rx.title().set_name("Sales");
        rx.x_axis().set_name("Categories");
        rx.y_axis().set_name("Amount");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Line,
        &Expect {
            title: Some("Sales"),
            legend: Some("r"),
            grouping: Some("standard"),
            axes: vec![(false, Some("Categories")), (true, Some("Amount"))],
            numfmt: "General",
            series: vec![ExpectSer {
                marker: Some(Some("circle")),
                labels: Some(vec!["showVal"]),
                name_ref: None,
                ..full_expect()
            }],
        },
    );
}

#[test]
fn line_defaults_to_no_markers() {
    let chart = Chart::new(ChartType::Line).series(Series::values("Sheet1!$B$2:$B$4"));
    compare_with_rx(rust_xlsxwriter::ChartType::Line, &chart, |rx| {
        rx.add_series().set_values("Sheet1!$B$2:$B$4");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Line,
        &Expect {
            title: None,
            legend: Some("r"),
            grouping: Some("standard"),
            axes: vec![(false, None), (true, None)],
            numfmt: "General",
            series: vec![ExpectSer {
                val_f: "Sheet1!$B$2:$B$4",
                val: vec![Some("10"), Some("20"), Some("30")],
                cat: None,
                name_ref: None,
                name_literal: None,
                marker: Some(Some("none")),
                labels: None,
            }],
        },
    );
}

#[test]
fn pie_matches_rx_and_validates() {
    let chart = Chart::new(ChartType::Pie)
        .series(full_series().data_labels(DataLabels::new().percent()))
        .title("Share");
    compare_with_rx(rust_xlsxwriter::ChartType::Pie, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$A$2:$A$4")
            .set_name("Sheet1!$B$1")
            .set_data_label(
                &rust_xlsxwriter::ChartDataLabel::new()
                    .show_percentage()
                    .clone(),
            );
        rx.title().set_name("Share");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Pie,
        &Expect {
            title: Some("Share"),
            legend: Some("r"),
            grouping: None,
            axes: vec![],
            numfmt: "General",
            series: vec![ExpectSer {
                labels: Some(vec!["showPercent"]),
                ..full_expect()
            }],
        },
    );
}

#[test]
fn scatter_matches_rx_and_validates() {
    let chart = Chart::new(ChartType::Scatter)
        .series(
            Series::values("Sheet1!$B$2:$B$4")
                .categories("Sheet1!$D$2:$D$4")
                .name("Measured"),
        )
        .title("Correlation")
        .x_axis_title("Input")
        .y_axis_title("Output");
    compare_with_rx(rust_xlsxwriter::ChartType::Scatter, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$D$2:$D$4")
            .set_name("Measured");
        rx.title().set_name("Correlation");
        rx.x_axis().set_name("Input");
        rx.y_axis().set_name("Output");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Scatter,
        &Expect {
            title: Some("Correlation"),
            legend: Some("r"),
            grouping: None,
            axes: vec![(true, Some("Input")), (true, Some("Output"))],
            numfmt: "General",
            series: vec![ExpectSer {
                val_f: "Sheet1!$B$2:$B$4",
                val: vec![Some("10"), Some("20"), Some("30")],
                cat: Some((
                    true,
                    "Sheet1!$D$2:$D$4",
                    vec![Some("1"), Some("2"), Some("3")],
                )),
                name_ref: None,
                name_literal: Some("Measured"),
                marker: None,
                labels: None,
            }],
        },
    );
}

#[test]
fn scatter_series_with_marker_follows_schema_order() {
    let chart = Chart::new(ChartType::Scatter).series(
        Series::values("Sheet1!$B$2:$B$4")
            .categories("Sheet1!$D$2:$D$4")
            .name("Measured")
            .marker(ChartMarker::Circle),
    );
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
    let space = dml::ChartSpaceView(ooxml_core::Lens::root(doc.root()).unwrap());
    let area = space.chart().unwrap().plot_area().unwrap();
    let scatter = area.scatter_chart_iter().next().unwrap();
    let series = scatter.scatter_chart_series_iter().next().unwrap();
    let children: Vec<_> = series
        .raw()
        .elements()
        .map(|node| node.name().local())
        .collect();
    assert_eq!(children, ["idx", "order", "tx", "spPr", "marker", "xVal", "yVal"]);
    compare_with_rx(rust_xlsxwriter::ChartType::Scatter, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$D$2:$D$4")
            .set_name("Measured")
            .set_marker(
                rust_xlsxwriter::ChartMarker::new()
                    .set_type(rust_xlsxwriter::ChartMarkerType::Circle),
            );
    });
}

#[test]
fn area_matches_rx_and_validates() {
    let chart = Chart::new(ChartType::Area)
        .series(full_series())
        .series(Series::values("Sheet1!$C$2:$C$4").name("Sheet1!$C$1"))
        .title("Growth")
        .x_axis_title("Categories")
        .y_axis_title("Amount");
    compare_with_rx(rust_xlsxwriter::ChartType::Area, &chart, |rx| {
        rx.add_series()
            .set_values("Sheet1!$B$2:$B$4")
            .set_categories("Sheet1!$A$2:$A$4")
            .set_name("Sheet1!$B$1");
        rx.add_series()
            .set_values("Sheet1!$C$2:$C$4")
            .set_name("Sheet1!$C$1");
        rx.title().set_name("Growth");
        rx.x_axis().set_name("Categories");
        rx.y_axis().set_name("Amount");
    });
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Area,
        &Expect {
            title: Some("Growth"),
            legend: Some("r"),
            grouping: Some("standard"),
            axes: vec![(false, Some("Categories")), (true, Some("Amount"))],
            numfmt: "General",
            series: vec![
                full_expect(),
                ExpectSer {
                    val_f: "Sheet1!$C$2:$C$4",
                    val: vec![Some("1"), Some("2"), Some("3")],
                    cat: None,
                    name_ref: Some(("Sheet1!$C$1", vec![Some("More")])),
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
            ],
        },
    );
}

#[test]
fn missing_points_are_omitted_never_zero() {
    // E2 holds B2*2 with its cached 20; E3's cache was stripped by the
    // B3 write in data_book, so it is a missing point.
    let chart = Chart::new(ChartType::Column)
        .series(Series::values("Sheet1!$E$2:$E$3"))
        .series(Series::values("Sheet1!$A$2:$A$4"))
        .series(Series::values("Sheet1!$F$2:$G$2"))
        .series(Series::values("Sheet1!$H$2:$H$2"));
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    assert!(!xml.contains("<c:v>0</c:v>"), "no zero-filled points");
    validate_chart(
        &xml,
        ChartType::Column,
        &Expect {
            title: None,
            legend: Some("r"),
            grouping: Some("clustered"),
            axes: vec![(false, None), (true, None)],
            numfmt: "General",
            series: vec![
                ExpectSer {
                    val_f: "Sheet1!$E$2:$E$3",
                    val: vec![Some("20"), None],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    val_f: "Sheet1!$A$2:$A$4",
                    val: vec![None, None, None],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    val_f: "Sheet1!$F$2:$G$2",
                    val: vec![None, None],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    // 2024-01-15T00:00:00Z is serial 45306 in 1900 mode:
                    // 45292 (2024-01-01) + 14 days.
                    val_f: "Sheet1!$H$2:$H$2",
                    val: vec![Some("45306")],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
            ],
        },
    );
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

#[test]
fn category_axis_kind_and_scatter_x() {
    let chart = Chart::new(ChartType::Column)
        .series(Series::values("Sheet1!$B$2:$B$4").categories("Sheet1!$D$2:$D$4"))
        .series(Series::values("Sheet1!$B$2:$B$4").categories("Sheet1!$F$2:$F$2"))
        .series(Series::values("Sheet1!$B$2:$B$4").categories("Sheet1!$H$2:$H$2"));
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Column,
        &Expect {
            title: None,
            legend: Some("r"),
            grouping: Some("clustered"),
            axes: vec![(false, None), (true, None)],
            numfmt: "General",
            series: vec![
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: Some((
                        true,
                        "Sheet1!$D$2:$D$4",
                        vec![Some("1"), Some("2"), Some("3")],
                    )),
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                // A boolean category is not numeric: strRef with TRUE text.
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: Some((false, "Sheet1!$F$2:$F$2", vec![Some("TRUE")])),
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: Some((true, "Sheet1!$H$2:$H$2", vec![Some("45306")])),
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
            ],
        },
    );

    // Scatter X values are always numRef, even for text categories —
    // a deliberate deviation from rust_xlsxwriter (ADR-0017 §7.1).
    let scatter = Chart::new(ChartType::Scatter)
        .series(Series::values("Sheet1!$B$2:$B$4").categories("Sheet1!$A$2:$A$4"));
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &scatter)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    assert!(!xml.contains("<c:v>0</c:v>"), "no zero-filled points");
    validate_chart(
        &xml,
        ChartType::Scatter,
        &Expect {
            title: None,
            legend: Some("r"),
            grouping: None,
            axes: vec![(true, None), (true, None)],
            numfmt: "General",
            series: vec![ExpectSer {
                val_f: "Sheet1!$B$2:$B$4",
                val: vec![Some("10"), Some("20"), Some("30")],
                cat: Some((true, "Sheet1!$A$2:$A$4", vec![None, None, None])),
                name_ref: None,
                name_literal: None,
                marker: None,
                labels: None,
            }],
        },
    );
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

#[test]
fn stacking_matches_rx() {
    for (ty, rx_ty, stacking, grouping, numfmt) in [
        (
            ChartType::Bar,
            rust_xlsxwriter::ChartType::BarStacked,
            Stacking::Stacked,
            "stacked",
            "General",
        ),
        (
            ChartType::Column,
            rust_xlsxwriter::ChartType::ColumnPercentStacked,
            Stacking::PercentStacked,
            "percentStacked",
            "0%",
        ),
        (
            ChartType::Line,
            rust_xlsxwriter::ChartType::LineStacked,
            Stacking::Stacked,
            "stacked",
            "General",
        ),
        (
            ChartType::Area,
            rust_xlsxwriter::ChartType::AreaPercentStacked,
            Stacking::PercentStacked,
            "percentStacked",
            "0%",
        ),
    ] {
        let chart = Chart::new(ty)
            .series(full_series())
            .series(Series::values("Sheet1!$C$2:$C$4").name("Sheet1!$C$1"))
            .stacking(stacking);
        compare_with_rx(rx_ty, &chart, |rx| {
            rx.add_series()
                .set_values("Sheet1!$B$2:$B$4")
                .set_categories("Sheet1!$A$2:$A$4")
                .set_name("Sheet1!$B$1");
            rx.add_series()
                .set_values("Sheet1!$C$2:$C$4")
                .set_name("Sheet1!$C$1");
        });
        let mut wb = data_book();
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap();
        let xml = chart_xml(&wb, CHART);
        if matches!(ty, ChartType::Bar | ChartType::Column) {
            assert!(xml.contains("<c:overlap val=\"100\"/>"), "{ty:?}");
        } else {
            assert!(!xml.contains("<c:overlap"), "{ty:?}");
        }
        // Line series default to explicit no-markers.
        let marker = matches!(ty, ChartType::Line).then_some(Some("none"));
        let mut first = full_expect();
        first.marker = marker;
        validate_chart(
            &xml,
            ty,
            &Expect {
                title: None,
                legend: Some("r"),
                grouping: Some(grouping),
                axes: vec![(false, None), (true, None)],
                numfmt,
                series: vec![
                    first,
                    ExpectSer {
                        val_f: "Sheet1!$C$2:$C$4",
                        val: vec![Some("1"), Some("2"), Some("3")],
                        cat: None,
                        name_ref: Some(("Sheet1!$C$1", vec![Some("More")])),
                        name_literal: None,
                        marker,
                        labels: None,
                    },
                ],
            },
        );
    }
}

#[test]
fn legend_positions_match_rx() {
    for (pos, rx_pos, val) in [
        (
            LegendPosition::Top,
            rust_xlsxwriter::ChartLegendPosition::Top,
            "t",
        ),
        (
            LegendPosition::Bottom,
            rust_xlsxwriter::ChartLegendPosition::Bottom,
            "b",
        ),
        (
            LegendPosition::Left,
            rust_xlsxwriter::ChartLegendPosition::Left,
            "l",
        ),
        (
            LegendPosition::Right,
            rust_xlsxwriter::ChartLegendPosition::Right,
            "r",
        ),
        (
            LegendPosition::TopRight,
            rust_xlsxwriter::ChartLegendPosition::TopRight,
            "tr",
        ),
    ] {
        let chart = Chart::new(ChartType::Column)
            .series(full_series())
            .legend_position(pos);
        compare_with_rx(rust_xlsxwriter::ChartType::Column, &chart, |rx| {
            rx.add_series()
                .set_values("Sheet1!$B$2:$B$4")
                .set_categories("Sheet1!$A$2:$A$4")
                .set_name("Sheet1!$B$1");
            rx.legend().set_position(rx_pos);
        });
        let mut wb = data_book();
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap();
        validate_chart(
            &chart_xml(&wb, CHART),
            ChartType::Column,
            &Expect {
                title: None,
                legend: Some(val),
                grouping: Some("clustered"),
                axes: vec![(false, None), (true, None)],
                numfmt: "General",
                series: vec![full_expect()],
            },
        );
    }
}

#[test]
fn markers_match_rx() {
    use rust_xlsxwriter::ChartMarkerType as RxMarker;
    for (marker, rx_marker) in [
        (ChartMarker::Automatic, None),
        (ChartMarker::None, None),
        (ChartMarker::Circle, Some(RxMarker::Circle)),
        (ChartMarker::Dash, Some(RxMarker::LongDash)),
        (ChartMarker::Diamond, Some(RxMarker::Diamond)),
        (ChartMarker::Dot, Some(RxMarker::ShortDash)),
        (ChartMarker::Plus, Some(RxMarker::PlusSign)),
        (ChartMarker::Square, Some(RxMarker::Square)),
        (ChartMarker::Star, Some(RxMarker::Star)),
        (ChartMarker::Triangle, Some(RxMarker::Triangle)),
        (ChartMarker::X, Some(RxMarker::X)),
    ] {
        let chart =
            Chart::new(ChartType::Line).series(Series::values("Sheet1!$B$2:$B$4").marker(marker));
        compare_with_rx(rust_xlsxwriter::ChartType::Line, &chart, |rx| {
            let series = rx.add_series().set_values("Sheet1!$B$2:$B$4");
            match marker {
                ChartMarker::Automatic => {
                    series.set_marker(rust_xlsxwriter::ChartMarker::new().set_automatic());
                }
                ChartMarker::None => {
                    series.set_marker(rust_xlsxwriter::ChartMarker::new().set_none());
                }
                _ => {
                    series.set_marker(
                        rust_xlsxwriter::ChartMarker::new().set_type(rx_marker.unwrap()),
                    );
                }
            }
        });
    }
}

#[test]
fn data_labels_match_rx() {
    for (labels, flags) in [
        (DataLabels::new().value(), vec!["showVal"]),
        (DataLabels::new().category(), vec!["showCatName"]),
        (DataLabels::new().percent(), vec!["showPercent"]),
        (
            DataLabels::new().series_name(),
            vec!["showVal", "showSerName"],
        ),
        (
            DataLabels::new().value().category().series_name().percent(),
            vec!["showVal", "showCatName", "showSerName", "showPercent"],
        ),
    ] {
        let chart = Chart::new(ChartType::Column)
            .series(Series::values("Sheet1!$B$2:$B$4").data_labels(labels));
        compare_with_rx(rust_xlsxwriter::ChartType::Column, &chart, |chart| {
            let mut label = rust_xlsxwriter::ChartDataLabel::new();
            if flags.contains(&"showVal") {
                label.show_value();
            }
            if flags.contains(&"showCatName") {
                label.show_category_name();
            }
            if flags.contains(&"showSerName") {
                label.show_series_name();
            }
            if flags.contains(&"showPercent") {
                label.show_percentage();
            }
            chart
                .add_series()
                .set_values("Sheet1!$B$2:$B$4")
                .set_data_label(&label.clone());
        });
        let mut wb = data_book();
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap();
        validate_chart(
            &chart_xml(&wb, CHART),
            ChartType::Column,
            &Expect {
                title: None,
                legend: Some("r"),
                grouping: Some("clustered"),
                axes: vec![(false, None), (true, None)],
                numfmt: "General",
                series: vec![ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: Some(flags),
                }],
            },
        );
    }
}

#[test]
fn anchor_forms_write_coordinates() {
    let chart = Chart::new(ChartType::Column).series(full_series());
    let mut wb = data_book();
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(
                Anchor::one_cell(
                    at("B2"),
                    Size::Emu {
                        width: 914_400,
                        height: 685_800
                    }
                ),
                &chart,
            )
            .unwrap(),
        2
    );
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(Anchor::absolute(10, 20, 100, 200), &chart)
            .unwrap(),
        3
    );
    let drawing = drawing_xml(&wb);
    assert!(drawing.contains("<xdr:oneCellAnchor "), "{drawing}");
    assert!(drawing.contains("<xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff>"), "{drawing}");
    assert!(
        drawing.contains("<xdr:ext cx=\"914400\" cy=\"685800\"/>"),
        "{drawing}"
    );
    assert!(drawing.contains("<xdr:absoluteAnchor "), "{drawing}");
    assert!(
        drawing.contains("<xdr:pos x=\"10\" y=\"20\"/><xdr:ext cx=\"100\" cy=\"200\"/>"),
        "{drawing}"
    );
    assert_sdk_parses(&wb);
}

#[test]
fn locality_matches_test_oracles_1() {
    let chart = Chart::new(ChartType::Column).series(full_series());
    let mut wb = data_book();
    let input = Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap(),
        2
    );
    let first = Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    unchanged_except(
        &input,
        &first,
        &[
            SHEET,
            DRAWING,
            "[Content_Types].xml",
            "xl/worksheets/_rels/sheet1.xml.rels",
            "xl/drawings/_rels/drawing1.xml.rels",
            CHART,
        ],
    );
    // The sheet gains exactly one `<drawing>` element.
    let edited = String::from_utf8(first.read_part(SHEET).unwrap()).unwrap();
    let start = edited.find("<drawing ").unwrap();
    let end = start + edited[start..].find("/>").unwrap() + 2;
    assert_eq!(
        format!("{}{}", &edited[..start], &edited[end..]).as_bytes(),
        input.read_part(SHEET).unwrap().as_slice()
    );
    // Registries: the chart override and both relationships.
    assert_eq!(first.content_type(CHART), Some(CHART_CT));
    assert_eq!(first.relationships(SHEET).unwrap().iter().count(), 1);
    assert_eq!(first.relationships(DRAWING).unwrap().iter().count(), 1);
    let first_anchor = first.read_part(DRAWING).unwrap();

    // A second chart appends to the drawing; the sheet stays untouched.
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(
                Anchor::one_cell(
                    at("J20"),
                    Size::Emu {
                        width: 100,
                        height: 100
                    }
                ),
                &chart,
            )
            .unwrap(),
        3
    );
    let after = Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    unchanged_except(
        &first,
        &after,
        &[
            DRAWING,
            "[Content_Types].xml",
            "xl/drawings/_rels/drawing1.xml.rels",
            "xl/charts/chart2.xml",
        ],
    );
    let grown = after.read_part(DRAWING).unwrap();
    assert!(grown.starts_with(first_anchor.strip_suffix(b"</xdr:wsDr>").unwrap()));
    assert_eq!(after.relationships(DRAWING).unwrap().iter().count(), 2);
    Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
}

#[test]
fn shape_ids_stay_unique_per_drawing_and_sheet() {
    use ooxml_xlsx::Image;
    let chart = Chart::new(ChartType::Column).series(full_series());
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_image(
            Anchor::one_cell(
                at("A6"),
                Size::Emu {
                    width: 100,
                    height: 100,
                },
            ),
            &Image::from_bytes(include_bytes!("images/blue.png").as_slice()).unwrap(),
        )
        .unwrap();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    wb.worksheet()
        .unwrap()
        .insert_chart(
            Anchor::one_cell(
                at("J20"),
                Size::Emu {
                    width: 100,
                    height: 100,
                },
            ),
            &chart,
        )
        .unwrap();
    let doc = XmlDocument::parse(&wb.package().read_part(DRAWING).unwrap()).unwrap();
    let mut seen = HashSet::new();
    let mut nodes = vec![doc.root()];
    while let Some(node) = nodes.pop() {
        nodes.extend(node.elements());
        if node.is(QName::new(XDR, "cNvPr")) {
            let id: u32 = node.attr(QName::new("", "id")).unwrap().parse().unwrap();
            assert_ne!(id, 0);
            assert!(seen.insert(id), "duplicate cNvPr id {id}");
        }
    }
    assert_eq!(seen, HashSet::from([2, 3, 4]));

    // VML shape numbers share the sheet's number space: the chart lands
    // above them and the union stays unique.
    let mut pkg = Package::from_bytes(data_book().to_bytes().unwrap()).unwrap();
    pkg.add_part(
        ooxml_core::PartNameRequest::Exact("xl/drawings/vmlDrawing1.vml".into()),
        "application/vnd.openxmlformats-officedocument.vmlDrawing",
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\"><v:shape id=\"_x0000_s900\"/></xml>"
            .as_bytes()
            .to_vec(),
    )
    .unwrap();
    let link = pkg
        .add_relationship(
            Some(SHEET),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing",
            ooxml_core::Target::Part("xl/drawings/vmlDrawing1.vml".into()),
        )
        .unwrap();
    let sheet = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    pkg.set_part(
        SHEET,
        sheet
            .replace(
                "</worksheet>",
                &format!(
                    "<legacyDrawing xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"{link}\"/></worksheet>"
                ),
            )
            .into_bytes(),
    )
    .unwrap();
    let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap(),
        901
    );
}

#[test]
fn series_name_forms() {
    // A reference name carries a strRef cache; anything else is literal.
    let chart = Chart::new(ChartType::Column)
        .series(Series::values("Sheet1!$B$2:$B$4").name("Sheet1!$B$1"))
        .series(Series::values("Sheet1!$B$2:$B$4").name("Plain & <text>"))
        .series(Series::values("Sheet1!$B$2:$B$4").name("B2:B4"))
        .series(Series::values("Sheet1!$B$2:$B$4").name(""));
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    validate_chart(
        &chart_xml(&wb, CHART),
        ChartType::Column,
        &Expect {
            title: None,
            legend: Some("r"),
            grouping: Some("clustered"),
            axes: vec![(false, None), (true, None)],
            numfmt: "General",
            series: vec![
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: None,
                    name_ref: Some(("Sheet1!$B$1", vec![Some("Values")])),
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: None,
                    name_ref: None,
                    name_literal: Some("Plain & <text>"),
                    marker: None,
                    labels: None,
                },
                // No sheet qualifier, so a literal rather than a reference.
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: None,
                    name_ref: None,
                    name_literal: Some("B2:B4"),
                    marker: None,
                    labels: None,
                },
                ExpectSer {
                    val_f: "Sheet1!$B$2:$B$4",
                    val: vec![Some("10"), Some("20"), Some("30")],
                    cat: None,
                    name_ref: None,
                    name_literal: None,
                    marker: None,
                    labels: None,
                },
            ],
        },
    );
}

#[test]
fn empty_titles_and_hidden_legend_are_omitted() {
    // Empty titles write no element — including axis titles on pie.
    let chart = Chart::new(ChartType::Pie)
        .series(full_series())
        .title("")
        .x_axis_title("")
        .y_axis_title("")
        .hide_legend();
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    assert!(!xml.contains("<c:title>"), "{xml}");
    validate_chart(
        &xml,
        ChartType::Pie,
        &Expect {
            title: None,
            legend: None,
            grouping: None,
            axes: vec![],
            numfmt: "General",
            series: vec![full_expect()],
        },
    );
}

#[test]
fn whole_row_and_column_ranges() {
    // Compact whole-row/column c:f with caches capped at the sheet's
    // used range (data_book uses rows 0..=3 and columns 0..=7).
    let chart = Chart::new(ChartType::Column)
        .series(Series::values("Sheet1!$2:$2"))
        .series(Series::values("Sheet1!$B:$B"));
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let doc = XmlDocument::parse(chart_xml(&wb, CHART).as_bytes()).unwrap();
    let space = dml::ChartSpaceView(ooxml_core::Lens::root(doc.root()).unwrap());
    let area = space.chart().unwrap().plot_area().unwrap();
    let bar = area.bar_chart_iter().next().unwrap();
    let sers: Vec<_> = bar.bar_chart_series_iter().collect();
    assert_eq!(sers.len(), 2);
    for (ser, formula, count, points) in [
        // Row 2 also holds the E2 cached formula (20) and the H2 date.
        (
            &sers[0],
            "Sheet1!$2:$2",
            8u32,
            vec![(1u32, "10"), (2, "1"), (3, "1"), (4, "20"), (7, "45306")],
        ),
        (
            &sers[1],
            "Sheet1!$B:$B",
            4u32,
            vec![(1u32, "10"), (2, "20"), (3, "30")],
        ),
    ] {
        let num_ref = ser.values().unwrap().number_reference().unwrap();
        assert_eq!(num_ref.formula().unwrap().text().as_ref(), formula);
        let cache = num_ref.numbering_cache().unwrap();
        assert_eq!(cache.point_count().unwrap().val().unwrap(), Some(count));
        let written: Vec<_> = cache
            .numeric_point_iter()
            .map(|pt| {
                (
                    pt.index().unwrap().unwrap(),
                    pt.numeric_value().unwrap().text().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            written,
            points
                .into_iter()
                .map(|(i, v)| (i, v.to_owned()))
                .collect::<Vec<_>>()
        );
    }
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

#[test]
fn whole_column_on_three_rows_caches_three_points() {
    let mut wb = Workbook::new().unwrap();
    let mut ws = wb.worksheet().unwrap();
    for row in 0..3 {
        ws.write_number(row, 0, row as f64 + 1.0).unwrap();
    }
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A:$A"));
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let doc = XmlDocument::parse(chart_xml(&wb, CHART).as_bytes()).unwrap();
    let space = dml::ChartSpaceView(ooxml_core::Lens::root(doc.root()).unwrap());
    let bar = space
        .chart()
        .unwrap()
        .plot_area()
        .unwrap()
        .bar_chart_iter()
        .next()
        .unwrap();
    let ser = bar.bar_chart_series_iter().next().unwrap();
    let num_ref = ser.values().unwrap().number_reference().unwrap();
    assert_eq!(num_ref.formula().unwrap().text().as_ref(), "Sheet1!$A:$A");
    let cache = num_ref.numbering_cache().unwrap();
    assert_eq!(cache.point_count().unwrap().val().unwrap(), Some(3));
    let written: Vec<_> = cache
        .numeric_point_iter()
        .map(|pt| pt.numeric_value().unwrap().text().into_owned())
        .collect();
    assert_eq!(written, ["1", "2", "3"]);
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

#[test]
fn control_chars_and_escapes_round_trip_through_caches() {
    let mut wb = Workbook::new().unwrap();
    let mut ws = wb.worksheet().unwrap();
    ws.write_string(0, 0, "a\u{1}b").unwrap();
    ws.write_string(1, 0, "_x0042_").unwrap();
    ws.write_number(0, 1, 1.0).unwrap();
    ws.write_number(1, 1, 2.0).unwrap();
    let chart = Chart::new(ChartType::Column).series(
        Series::values("Sheet1!$B$1:$B$2")
            .categories("Sheet1!$A$1:$A$2")
            .name("_x0042_"),
    );
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    // (a) The part carries no character XML 1.0 forbids.
    for byte in xml.bytes() {
        assert!(
            !matches!(byte, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F),
            "forbidden byte {byte:#x}"
        );
    }
    assert!(xml.contains("_x0001_"), "{xml}");
    assert!(xml.contains("_x005F_x0042_"), "{xml}");
    // (b) Decoding the written points restores the original strings.
    let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
    let space = dml::ChartSpaceView(ooxml_core::Lens::root(doc.root()).unwrap());
    let bar = space
        .chart()
        .unwrap()
        .plot_area()
        .unwrap()
        .bar_chart_iter()
        .next()
        .unwrap();
    let ser = bar.bar_chart_series_iter().next().unwrap();
    let str_ref = ser
        .category_axis_data()
        .unwrap()
        .string_reference()
        .unwrap();
    let decoded: Vec<_> = str_ref
        .string_cache()
        .unwrap()
        .string_point_iter()
        .map(|pt| ooxml_xlsx::__xstring_decode(&pt.numeric_value().unwrap().text()).into_owned())
        .collect();
    assert_eq!(decoded, ["a\u{1}b", "_x0042_"]);
    let tx = dml::SeriesTextView(
        ooxml_core::Lens::root(child(ser.raw(), CHART_NS, "tx").unwrap()).unwrap(),
    );
    assert_eq!(
        ooxml_xlsx::__xstring_decode(&tx.numeric_value().unwrap().text()),
        "_x0042_"
    );
    assert_sdk_parses(&wb);
    assert_refs_lex(&wb);
}

#[test]
fn markers_are_refused_off_line_and_scatter() {
    let baseline = data_book().to_bytes().unwrap();
    for ty in [
        ChartType::Bar,
        ChartType::Column,
        ChartType::Pie,
        ChartType::Area,
    ] {
        let chart = Chart::new(ty).series(full_series().marker(ChartMarker::Circle));
        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        let result = wb.worksheet().unwrap().insert_chart(anchor(), &chart);
        std::assert_matches!(result, Err(Error::InvalidChart { .. }), "{ty:?}");
        assert_eq!(wb.to_bytes().unwrap(), baseline, "{ty:?}");
    }
    // Automatic markers stay accepted everywhere.
    let chart = Chart::new(ChartType::Column).series(full_series().marker(ChartMarker::Automatic));
    let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    assert!(!chart_xml(&wb, CHART).contains("<c:marker>"));
}

#[test]
fn refusals_keep_every_byte() {
    let baseline = data_book().to_bytes().unwrap();
    let chart = Chart::new(ChartType::Column).series(full_series());
    let attempt = |chart: &Chart, anchor: Anchor| {
        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        let result = wb.worksheet().unwrap().insert_chart(anchor, chart);
        (result, wb.to_bytes().unwrap())
    };
    // Missing sheets.
    for bad in [
        Chart::new(ChartType::Column).series(Series::values("Nope!$A$1:$A$3")),
        Chart::new(ChartType::Column)
            .series(Series::values("Sheet1!$B$2:$B$4").categories("Nope!$A$2:$A$4")),
        Chart::new(ChartType::Column).series(Series::values("Sheet1!$B$2:$B$4").name("Nope!$A$1")),
    ] {
        let (result, after) = attempt(&bad, anchor());
        std::assert_matches!(result, Err(Error::NoSuchSheet(_)));
        assert_eq!(after, baseline);
    }
    // References that do not lex as a sheet-qualified range.
    for bad in [
        "B2:B6",
        "Sheet1!ZZZ",
        "Sheet1!A1:B2:C3",
        "MyName",
        "Sheet1:Sheet2!A1",
        "[1]Book!A1",
        "Sheet1!#REF!",
        "'Unclosed!A1",
        "",
    ] {
        let invalid = Chart::new(ChartType::Column).series(Series::values(bad));
        let (result, after) = attempt(&invalid, anchor());
        std::assert_matches!(result, Err(Error::InvalidFormula { .. }), "{bad:?}");
        assert_eq!(after, baseline, "{bad:?}");
    }
    // Chart definitions that cannot be written.
    for (bad, anchor) in [
        (Chart::new(ChartType::Column), anchor()),
        (
            Chart::new(ChartType::Column).series(full_series()),
            Anchor::one_cell(at("B2"), Size::Natural),
        ),
        (
            Chart::new(ChartType::Column).series(full_series()),
            Anchor::Unresolved,
        ),
        (
            Chart::new(ChartType::Column).series(full_series()),
            Anchor::two_cell(at("H12"), at("D2")),
        ),
        (
            Chart::new(ChartType::Column).series(full_series()),
            Anchor::absolute(0, 0, 0, 1),
        ),
        (
            Chart::new(ChartType::Pie)
                .series(full_series())
                .stacking(Stacking::Stacked),
            anchor(),
        ),
        (
            Chart::new(ChartType::Scatter)
                .series(full_series())
                .stacking(Stacking::PercentStacked),
            anchor(),
        ),
        (
            Chart::new(ChartType::Pie)
                .series(full_series())
                .x_axis_title("x"),
            anchor(),
        ),
        (
            Chart::new(ChartType::Scatter).series(Series::values("Sheet1!$B$2:$B$4")),
            anchor(),
        ),
        (
            Chart::new(ChartType::Column)
                .series(full_series())
                .title("bad\x07title"),
            anchor(),
        ),
    ] {
        let (result, after) = attempt(&bad, anchor);
        std::assert_matches!(result, Err(Error::InvalidChart { .. }));
        assert_eq!(after, baseline);
    }
    // A broken drawing behind a live `<drawing>` reference refuses.
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    let with_drawing = wb.to_bytes().unwrap();
    let mut pkg = Package::from_bytes(with_drawing.clone()).unwrap();
    pkg.set_part(DRAWING, b"<broken>".to_vec()).unwrap();
    let broken = pkg.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(broken.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet().unwrap().insert_chart(anchor(), &chart),
        Err(Error::PartNotEditable { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), broken);
    // An AlternateContent-wrapped `<drawing>` reference refuses.
    let mut pkg = Package::from_bytes(baseline.clone()).unwrap();
    let sheet = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    pkg.set_part(
        SHEET,
        sheet
            .replace(
                "</worksheet>",
                "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Fallback><drawing xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/></mc:Fallback></mc:AlternateContent></worksheet>",
            )
            .into_bytes(),
    )
    .unwrap();
    let wrapped = pkg.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(wrapped.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet().unwrap().insert_chart(anchor(), &chart),
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(wb.to_bytes().unwrap(), wrapped);
}

#[test]
fn series_on_a_chartsheet_is_refused() {
    let base = common::p1::book(&[("A", "")], "", "");
    let wb = common::text(&base, "xl/workbook.xml").replace(
        "</sheets>",
        "<sheet name=\"C\" sheetId=\"9\" r:id=\"rId9\"/></sheets>",
    );
    let rels = common::text(&base, "xl/_rels/workbook.xml.rels").replace(
        "</Relationships>",
        "<Relationship Id=\"rId9\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet\" Target=\"chartsheets/sheet1.xml\"/></Relationships>",
    );
    let ct = common::text(&base, "[Content_Types].xml").replace(
        "</Types>",
        "<Override PartName=\"/xl/chartsheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml\"/></Types>",
    );
    let input = common::rebuild(
        &base,
        &[
            ("xl/workbook.xml", wb.into_bytes()),
            ("xl/_rels/workbook.xml.rels", rels.into_bytes()),
            ("[Content_Types].xml", ct.into_bytes()),
            (
                "xl/chartsheets/sheet1.xml",
                br#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#
                    .to_vec(),
            ),
        ],
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("C!$A$1:$A$3"));
    std::assert_matches!(
        wb.worksheet().unwrap().insert_chart(
            Anchor::two_cell(
                CellIndex::new(0, 5).unwrap(),
                CellIndex::new(10, 10).unwrap()
            ),
            &chart,
        ),
        Err(Error::NotAWorksheet(_))
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[cfg(feature = "fault-injection")]
#[test]
fn registry_order_and_post_apply_poison() {
    use ooxml_xlsx::ApplyStep;
    let chart = Chart::new(ChartType::Column).series(full_series());
    let baseline = data_book().to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
    wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
    std::assert_matches!(
        wb.worksheet().unwrap().insert_chart(anchor(), &chart),
        Err(Error::Core(ooxml_core::Error::RegistryRefused {
            reason: ooxml_core::RegistryRefusal::StalePlan,
            ..
        }))
    );
    assert_eq!(wb.to_bytes().unwrap(), baseline);
    assert_eq!(
        wb.worksheet()
            .unwrap()
            .insert_chart(anchor(), &chart)
            .unwrap(),
        2
    );

    for panic in [false, true] {
        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        if panic {
            wb.inject_apply_panic(ApplyStep::ChartDrawing);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wb
                    .worksheet()
                    .unwrap()
                    .insert_chart(anchor(), &chart)))
                .is_err()
            );
        } else {
            wb.inject_apply_failure(ApplyStep::ChartDrawing);
            std::assert_matches!(
                wb.worksheet().unwrap().insert_chart(anchor(), &chart),
                Err(Error::Poisoned(_))
            );
        }
        assert!(
            wb.package().contains(DRAWING),
            "the registry is applied before the worksheet insertion"
        );
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));
    }
}

#[test]
fn chart_refs_follow_sheet_rename() {
    let chart = Chart::new(ChartType::Column)
        .series(full_series())
        .title("Sales");
    let mut wb = data_book();
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &chart)
        .unwrap();
    wb.rename_sheet("Sheet1", "My Data").unwrap();
    let xml = chart_xml(&wb, CHART);
    assert!(xml.contains("<c:f>'My Data'!$B$2:$B$4</c:f>"), "{xml}");
    assert!(xml.contains("<c:f>'My Data'!$A$2:$A$4</c:f>"), "{xml}");
    assert!(xml.contains("<c:f>'My Data'!$B$1</c:f>"), "{xml}");
    Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();

    // Quoted names parse back as references on the renamed sheet.
    let mut wb = data_book();
    wb.rename_sheet("Sheet1", "My Data").unwrap();
    let quoted = Chart::new(ChartType::Column).series(
        Series::values("'My Data'!$B$2:$B$4")
            .categories("'My Data'!A2:A4")
            .name("'My Data'!B1"),
    );
    wb.worksheet()
        .unwrap()
        .insert_chart(anchor(), &quoted)
        .unwrap();
    let xml = chart_xml(&wb, CHART);
    assert!(xml.contains("<c:f>'My Data'!$B$2:$B$4</c:f>"), "{xml}");
    assert!(xml.contains("<c:f>'My Data'!$A$2:$A$4</c:f>"), "{xml}");
    assert!(xml.contains("<c:f>'My Data'!$B$1</c:f>"), "{xml}");
}

#[test]
fn chart_refs_to_a_deleted_sheet_dangle() {
    let sd = "<row r=\"2\"><c r=\"B2\" t=\"n\"><v>10</v></c></row><row r=\"3\"><c r=\"B3\" t=\"n\"><v>20</v></c></row>";
    let base = common::p1::book(&[("A", ""), ("B", sd)], "", "");
    let mut wb = Workbook::from_bytes(base).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("B!$B$2:$B$3"));
    wb.worksheet_by_name("A")
        .unwrap()
        .insert_chart(
            Anchor::two_cell(
                CellIndex::new(0, 5).unwrap(),
                CellIndex::new(10, 10).unwrap(),
            ),
            &chart,
        )
        .unwrap();
    wb.delete_sheet("B").unwrap();
    let xml = chart_xml(&wb, "xl/charts/chart1.xml");
    assert!(xml.contains("#REF!"), "{xml}");
    Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
}

/// Corpus sweep (ignored; `OOXML_XLSX_CORPUS=<dir>` of POI `test-data/
/// spreadsheet`). On the first worksheet of every readable package, a
/// chart over a free data block is either refused with every byte
/// unchanged, or its output reopens and passes the chart checks.
#[test]
#[ignore = "needs a local corpus: OOXML_XLSX_CORPUS=<dir>"]
fn corpus_sweep() {
    use std::collections::BTreeMap;
    let dir = std::env::var("OOXML_XLSX_CORPUS").expect("OOXML_XLSX_CORPUS");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
        })
        .collect();
    files.sort();
    let mut results: BTreeMap<String, usize> = BTreeMap::new();
    for path in files {
        let input = std::fs::read(&path).unwrap();
        let Ok(mut wb) = Workbook::from_bytes(input.clone()) else {
            *results.entry("open refusal".into()).or_insert(0) += 1;
            continue;
        };
        let baseline = wb.to_bytes().unwrap();
        let Ok(mut ws) = wb.worksheet() else {
            *results.entry("worksheet refusal".into()).or_insert(0) += 1;
            continue;
        };
        let name = ws.name().to_owned();
        // A free 4x2 data block in far columns.
        let free = [
            "XFC1", "XFC2", "XFC3", "XFC4", "XFD1", "XFD2", "XFD3", "XFD4",
        ]
        .into_iter()
        .all(|a1| matches!(ws.cell_a1(a1), Ok(None)));
        if !free {
            *results.entry("no free block".into()).or_insert(0) += 1;
            continue;
        }
        let data: Vec<(u32, u32, &str)> = vec![
            (0, 16381, "Cat"),
            (0, 16382, "Values"),
            (1, 16381, "a"),
            (2, 16381, "b"),
            (3, 16381, "c"),
        ];
        let mut failed = false;
        for (row, col, text) in data {
            if ws.write_string(row, col, text).is_err() {
                failed = true;
                break;
            }
        }
        for (row, value) in [(1, 10.0), (2, 20.0), (3, 30.0)] {
            if !failed && ws.write_number(row, 16382, value).is_err() {
                failed = true;
            }
        }
        if failed {
            *results.entry("data refusal".into()).or_insert(0) += 1;
            assert_eq!(wb.to_bytes().unwrap(), baseline, "{}", path.display());
            continue;
        }
        let after_data = wb.to_bytes().unwrap();
        let quoted = name.replace('\'', "''");
        let chart = Chart::new(ChartType::Column)
            .series(
                Series::values(format!("'{quoted}'!$XFD$2:$XFD$4"))
                    .categories(format!("'{quoted}'!$XFC$2:$XFC$4"))
                    .name(format!("'{quoted}'!$XFD$1")),
            )
            .title("Sweep");
        let anchor = Anchor::two_cell(
            CellIndex::new(900_000, 16360).unwrap(),
            CellIndex::new(900_010, 16370).unwrap(),
        );
        let charts_before: HashSet<String> = wb
            .package()
            .part_names()
            .filter(|part| wb.package().content_type(part) == Some(CHART_CT))
            .map(str::to_owned)
            .collect();
        match wb.worksheet().unwrap().insert_chart(anchor, &chart) {
            Ok(id) => {
                *results.entry("chart success".into()).or_insert(0) += 1;
                let out = wb.to_bytes().unwrap();
                let mut reopened = Workbook::from_bytes(out.clone())
                    .unwrap_or_else(|error| panic!("{}: reopen: {error}", path.display()));
                assert!(
                    reopened.edit_refusal().is_none(),
                    "{}: {:?}",
                    path.display(),
                    reopened.edit_refusal()
                );
                assert_ne!(id, 0);
                assert_sdk_parses(&reopened);
                // Only the new chart's references are ours to lex.
                let added: Vec<String> = reopened
                    .package()
                    .part_names()
                    .filter(|part| {
                        reopened.package().content_type(part) == Some(CHART_CT)
                            && !charts_before.contains(*part)
                    })
                    .map(str::to_owned)
                    .collect();
                assert_eq!(added.len(), 1, "{}: {added:?}", path.display());
                assert_refs_lex_in(&reopened, &added);
                // Oracle 2 for our allocation: the new id is nonzero and
                // unique within the sheet's drawing (ids repeat across
                // drawings of other sheets, and pre-existing id="0"
                // duplicates are the file's own state).
                let sheet_part = reopened.worksheet().unwrap().part_name().to_owned();
                // The sheet's drawing via its `<drawing r:id>` (a sheet
                // may carry several drawing relationships).
                let sheet_doc =
                    XmlDocument::parse(&reopened.package().read_part(&sheet_part).unwrap())
                        .unwrap();
                let link = sheet_doc
                    .root()
                    .elements()
                    .find(|node| {
                        node.is(QName::new(
                            "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
                            "drawing",
                        ))
                    })
                    .unwrap();
                let rels = reopened.package().relationships(&sheet_part).unwrap();
                let drawing = rels
                    .resolve(
                        rels.by_id(
                            link.attr(QName::new(
                                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
                                "id",
                            ))
                            .unwrap(),
                        )
                        .unwrap(),
                    )
                    .unwrap();
                let doc =
                    XmlDocument::parse(&reopened.package().read_part(&drawing).unwrap()).unwrap();
                let mut hits = 0;
                let mut nodes = vec![doc.root()];
                while let Some(node) = nodes.pop() {
                    nodes.extend(node.elements());
                    if node.is(QName::new(XDR, "cNvPr"))
                        && node.attr(QName::new("", "id")).is_some_and(|found| {
                            found.parse::<u32>().is_ok_and(|found| found == id)
                        })
                    {
                        hits += 1;
                    }
                }
                assert_eq!(hits, 1, "{}: id {id} in {drawing}", path.display());
            }
            Err(error) => {
                let kind = format!("{error:?}");
                *results
                    .entry(format!(
                        "chart refusal {}",
                        kind.split([' ', '(']).next().unwrap()
                    ))
                    .or_insert(0) += 1;
                assert_eq!(wb.to_bytes().unwrap(), after_data, "{}", path.display());
            }
        }
    }
    for (result, count) in &results {
        eprintln!("{result}: {count}");
    }
    assert!(results.contains_key("chart success"), "{results:?}");
}

const CHARTSHEET: &str = "xl/chartsheets/sheet1.xml";
const CHARTSHEET_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml";
const WORKBOOK_RELS: &str = "xl/_rels/workbook.xml.rels";
const CONTENT_TYPES: &str = "[Content_Types].xml";

fn chart_sheet_book() -> Chart {
    Chart::new(ChartType::Column)
        .series(full_series())
        .title("Sales")
}

fn assert_registry_appends(before: &Package, after: &Package, part: &str, appended: usize) {
    let old = before.read_part(part).unwrap();
    let mut new = after.read_part(part).unwrap();
    let xml = XmlDocument::parse(&new).unwrap();
    let before_xml = XmlDocument::parse(&old).unwrap();
    let old_count = before_xml.root().elements().count();
    let nodes: Vec<_> = xml.root().elements().collect();
    assert_eq!(nodes.len(), old_count + appended, "{part}");
    let start = nodes[old_count - 1].span().unwrap().end();
    let end = nodes.last().unwrap().span().unwrap().end();
    new.drain(start..end);
    assert_eq!(new, old, "{part}");
}

fn assert_new_chart_sheet(before: &Package, after: &Workbook) {
    use ooxmlsdk::sdk::SdkType as _;
    let pkg = after.package();
    let sheet = pkg
        .part_names()
        .find(|p| !before.contains(p) && pkg.content_type(p) == Some(CHARTSHEET_CT))
        .unwrap();
    let workbook = after.workbook_part();
    let workbook_rels = ooxml_core::opc::rels_part_name(Some(workbook));
    let rels = pkg.relationships(workbook).unwrap();
    let rel = rels
        .iter()
        .find(|rel| rels.resolve(rel).as_deref() == Some(sheet))
        .unwrap();
    assert!(rel.rel_type.ends_with("/chartsheet"), "{rel:?}");
    let old_rels = before.relationships(workbook).unwrap();
    assert!(!old_rels.iter().any(|old| old.id == rel.id));
    let old_wb = XmlDocument::parse(&before.read_part(workbook).unwrap()).unwrap();
    let new_wb = XmlDocument::parse(&pkg.read_part(workbook).unwrap()).unwrap();
    let sheet_ids = |doc: &XmlDocument| {
        doc.root()
            .elements()
            .find(|e| e.name().local() == "sheets").unwrap()
            .elements()
            .map(|e| e.attr(QName::new("", "sheetId")).unwrap().parse::<u32>().unwrap())
            .collect::<Vec<_>>()
    };
    let old_ids = sheet_ids(&old_wb);
    let new_ids = sheet_ids(&new_wb);
    assert_eq!(new_ids.len(), old_ids.len() + 1);
    assert!(new_ids.iter().max() > old_ids.iter().max());
    let rels = pkg.relationships(sheet).unwrap();
    assert_eq!(rels.iter().count(), 1);
    let rel = rels.iter().next().unwrap();
    assert!(rel.rel_type.ends_with("/drawing"));
    let drawing = rels.resolve(rel).unwrap();
    let rels = pkg.relationships(&drawing).unwrap();
    assert_eq!(rels.iter().count(), 1);
    let rel = rels.iter().next().unwrap();
    assert!(rel.rel_type.ends_with("/chart"));
    let chart = rels.resolve(rel).unwrap();
    let sheet_rels = ooxml_core::opc::rels_part_name(Some(sheet));
    let drawing_rels = ooxml_core::opc::rels_part_name(Some(&drawing));
    let app = pkg.package_relationships()
        .by_type("http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties")
        .next()
        .and_then(|rel| pkg.package_relationships().resolve(rel));
    unchanged_except(
        before,
        pkg,
        &[
            workbook,
            &workbook_rels,
            app.as_deref().unwrap_or("docProps/app.xml"),
            CONTENT_TYPES,
            sheet,
            &sheet_rels,
            &drawing,
            &drawing_rels,
            &chart,
        ],
    );
    assert_registry_appends(before, pkg, &workbook_rels, 1);
    let overrides = [sheet, &drawing, &chart, &sheet_rels, &drawing_rels]
        .into_iter()
        .filter(|part| {
            let ext = part.rsplit_once('.').unwrap().1;
            let ty = pkg.content_type(part).unwrap();
            !before.content_types().defaults().iter().any(|(e, t)| {
                e.eq_ignore_ascii_case(ext) && t.eq_ignore_ascii_case(ty)
            })
        })
        .count();
    assert_registry_appends(before, pkg, CONTENT_TYPES, overrides);
    ooxmlsdk::schemas::schemas_openxmlformats_org_spreadsheetml_2006_main::Chartsheet::from_bytes(
        &pkg.read_part(sheet).unwrap(),
    )
    .unwrap();
    ooxmlsdk::schemas::schemas_openxmlformats_org_drawingml_2006_spreadsheet_drawing::WorksheetDrawing::from_bytes(
        &pkg.read_part(&drawing).unwrap(),
    ).unwrap();
    ooxmlsdk::schemas::schemas_openxmlformats_org_drawingml_2006_chart::ChartSpace::from_bytes(
        &pkg.read_part(&chart).unwrap(),
    )
    .unwrap();
    let xml = XmlDocument::parse(&pkg.read_part(&drawing).unwrap()).unwrap();
    let anchors: Vec<_> = xml.root().elements().collect();
    assert_eq!(anchors.len(), 1);
    assert!(anchors[0].is(QName::new(XDR, "absoluteAnchor")));
    let frame = anchors[0]
        .elements()
        .find(|e| e.is(QName::new(XDR, "graphicFrame")))
        .unwrap();
    let ids: Vec<_> = frame
        .elements()
        .next()
        .unwrap()
        .elements()
        .filter(|e| e.is(QName::new(XDR, "cNvPr")))
        .map(|e| {
            e.attr(QName::new("", "id"))
                .unwrap()
                .parse::<u32>()
                .unwrap()
        })
        .collect();
    assert_eq!(ids, [2]);
    assert_refs_lex_in(after, &[chart]);
}

fn app_headings(wb: &Workbook) -> (Vec<String>, Vec<String>) {
    let xml = XmlDocument::parse(&wb.package().read_part("docProps/app.xml").unwrap()).unwrap();
    let vector = |name| {
        xml.root()
            .elements()
            .find(|n| n.name().local() == name)
            .unwrap()
            .elements()
            .next()
            .unwrap()
    };
    let headings = vector("HeadingPairs")
        .elements()
        .map(|v| v.elements().next().unwrap().text().into_owned())
        .collect();
    let titles = vector("TitlesOfParts")
        .elements()
        .map(|v| v.text().into_owned())
        .collect();
    (headings, titles)
}

#[test]
fn refresh_refuses_a_range_too_large_to_cache_without_changes() {
    let mut wb = data_book();
    wb.add_chart_sheet("Plot", &chart_sheet_book(), 1).unwrap();
    let bytes = wb.to_bytes().unwrap();
    let chart = chart_xml(&wb, CHART).replacen(
        "Sheet1!$B$2:$B$4</c:f>",
        "Sheet1!$A$1:$XFD$1048576</c:f>",
        1,
    );
    let input = common::p1::with_part(&bytes, CHART, &chart);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(
        wb.refresh_chart_caches(),
        Err(Error::ChartNotRefreshable { part, reason })
            if part == CHART && reason == "series range is too large to cache"
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn chart_sheet_matches_rx_and_keeps_unrelated_parts() {
    let mut wb = data_book();
    let baseline = wb.to_bytes().unwrap();
    let mut rx = rust_xlsxwriter::Workbook::new();
    rx_data(rx.add_worksheet());
    let mut chart = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Column);
    chart
        .add_series()
        .set_values("Sheet1!$B$2:$B$4")
        .set_categories("Sheet1!$A$2:$A$4")
        .set_name("Sheet1!$B$1");
    chart.title().set_name("Sales");
    rx.add_chartsheet()
        .set_name("Plot")
        .unwrap()
        .set_zoom_to_fit(true)
        .insert_chart(0, 0, &chart)
        .unwrap();
    let expected = rx.save_to_buffer().unwrap();

    wb.add_chart_sheet("Plot", &chart_sheet_book(), 1).unwrap();
    let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["Sheet1", "Plot"]);
    assert_new_chart_sheet(&Package::from_bytes(baseline).unwrap(), &wb);
    let doc = XmlDocument::parse(chart_xml(&wb, CHART).as_bytes()).unwrap();
    assert_chart_schema_order(doc.root());
    for part in [CHARTSHEET, DRAWING, CHART] {
        assert_same_structure(&chart_xml(&wb, part), &rx_part(&expected, part));
    }
    let (headings, titles) = app_headings(&wb);
    assert_eq!(headings, ["Worksheets", "1", "Charts", "1"]);
    assert_eq!(titles, ["Sheet1", "Plot"]);
}

fn sheet_function_book(calc: &str) -> Vec<u8> {
    common::p1::book(
        &[(
            "Sheet1",
            r#"<row r="1"><c r="A1"><v>10</v></c><c r="B1"><f>_xlfn.SHEETS()</f><v>1</v></c></row><row r="2"><c r="B2"><f>_xlfn.SHEET(Sheet1!A1)</f><v>1</v></c></row>"#,
        )],
        "",
        calc,
    )
}

#[test]
fn chart_sheet_invalidation_matches_worksheet_addition() {
    use ooxml_xlsx::CalcPolicy;

    let input = sheet_function_book("");
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$1"));
    for policy in [
        CalcPolicy::StripDependentCaches,
        CalcPolicy::KeepStaleCaches,
    ] {
        let mut worksheet = Workbook::from_bytes(input.clone()).unwrap();
        let mut chartsheet = Workbook::from_bytes(input.clone()).unwrap();
        if policy == CalcPolicy::KeepStaleCaches {
            worksheet.set_calc_policy(policy);
            chartsheet.set_calc_policy(policy);
        }
        worksheet.add_sheet("Plot", 0).unwrap();
        chartsheet.add_chart_sheet("Plot", &chart, 0).unwrap();

        let bytes = chartsheet.to_bytes().unwrap();
        assert_eq!(
            common::part(&bytes, SHEET),
            chart_xml(&worksheet, SHEET).as_bytes()
        );
        assert!(common::text(&bytes, "xl/workbook.xml").contains("fullCalcOnLoad=\"1\""));
        let mut reopened = Workbook::from_bytes(bytes).unwrap();
        let sheet = reopened.worksheet_by_name("Sheet1").unwrap();
        for (row, formula) in ["_xlfn.SHEETS()", "_xlfn.SHEET(Sheet1!A1)"]
            .into_iter()
            .enumerate()
        {
            let cell = sheet.cell(row as u32, 1).unwrap().unwrap();
            assert_eq!(cell.formula().as_deref(), Some(formula));
            let cached = if policy == CalcPolicy::KeepStaleCaches {
                CellValue::Number(1.0)
            } else {
                CellValue::Empty
            };
            assert_eq!(cell.value().unwrap(), cached);
        }
    }
}

#[test]
fn chart_sheet_iterative_calculation_refuses_without_changes() {
    let input = sheet_function_book(r#"<calcPr iterate="1"/>"#);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$1"));
    std::assert_matches!(
        wb.add_chart_sheet("Plot", &chart, 0),
        Err(Error::IterativeCalculation)
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn chart_sheet_extended_properties_order() {
    for existing_chart in [false, true] {
        let mut rx = rust_xlsxwriter::Workbook::new();
        rx_data(rx.add_worksheet());
        rx.define_name("SalesData", "=Sheet1!$B$2:$B$4").unwrap();
        if existing_chart {
            let mut chart = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Column);
            chart.add_series().set_values("Sheet1!$B$2:$B$4");
            rx.add_chartsheet()
                .set_name("Existing")
                .unwrap()
                .insert_chart(0, 0, &chart)
                .unwrap();
        }
        let mut wb = Workbook::from_bytes(rx.save_to_buffer().unwrap()).unwrap();
        wb.add_chart_sheet("Plot", &chart_sheet_book(), 0).unwrap();
        let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
        let (headings, titles) = app_headings(&wb);
        assert_eq!(
            headings,
            [
                "Worksheets",
                "1",
                "Charts",
                if existing_chart { "2" } else { "1" },
                "Named Ranges",
                "1"
            ]
        );
        let mut expected = vec!["Sheet1", "Plot"];
        if existing_chart {
            expected.push("Existing");
        }
        expected.push("SalesData");
        assert_eq!(titles, expected);
    }
}

#[test]
fn chart_sheet_addition_keeps_absent_extended_properties_absent() {
    let mut wb = Workbook::from_bytes(sheet_function_book("")).unwrap();
    let chart = Chart::new(ChartType::Column).series(Series::values("Sheet1!$A$1"));
    wb.add_chart_sheet("Plot", &chart, 0).unwrap();
    let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["Plot", "Sheet1"]);
    assert!(!wb.package().contains("docProps/app.xml"));
    assert!(
        wb.package()
            .package_relationships()
            .iter()
            .all(|r| !r.rel_type.ends_with("/extended-properties"))
    );
}

#[test]
fn new_chart_sheet_cannot_be_used_as_a_worksheet_or_series_source() {
    let mut wb = data_book();
    wb.add_chart_sheet("Plot", &chart_sheet_book(), 1).unwrap();
    let input = wb.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();

    std::assert_matches!(wb.worksheet_by_name("Plot"), Err(Error::NotAWorksheet(name)) if name == "Plot");
    let chart = Chart::new(ChartType::Column).series(Series::values("Plot!$A$1:$A$3"));
    std::assert_matches!(wb.add_chart_sheet("Other", &chart, 2), Err(Error::NotAWorksheet(name)) if name == "Plot");
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn chart_numbering_is_shared_across_additions_and_chart_sheet_deletion() {
    let mut wb = data_book();
    let embedded = Chart::new(ChartType::Column)
        .series(full_series())
        .title("Embedded");
    let sheet_chart = chart_sheet_book();
    wb.worksheet_by_name("Sheet1")
        .unwrap()
        .insert_chart(anchor(), &embedded)
        .unwrap();
    let chart1 = chart_xml(&wb, CHART);

    wb.add_chart_sheet("Plot", &sheet_chart, 1).unwrap();
    assert!(chart_xml(&wb, "xl/charts/chart2.xml").contains("Sales"));
    wb.delete_sheet("Plot").unwrap();
    assert!(!wb.package().contains("xl/charts/chart2.xml"));
    wb.add_chart_sheet("Replacement", &sheet_chart, 1).unwrap();
    wb.worksheet_by_name("Sheet1")
        .unwrap()
        .insert_chart(anchor(), &embedded)
        .unwrap();

    let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(chart_xml(&wb, CHART), chart1);
    assert!(!wb.package().contains("xl/charts/chart2.xml"));
    assert!(chart_xml(&wb, "xl/charts/chart3.xml").contains("Sales"));
    assert!(chart_xml(&wb, "xl/charts/chart4.xml").contains("Embedded"));
    let drawing_rels = "xl/drawings/_rels/drawing1.xml.rels";
    let chart_sheet_drawing_rels = "xl/drawings/_rels/drawing3.xml.rels";
    assert!(chart_xml(&wb, drawing_rels).contains("/chart1.xml"));
    assert!(chart_xml(&wb, drawing_rels).contains("/chart4.xml"));
    assert!(chart_xml(&wb, chart_sheet_drawing_rels).contains("/chart3.xml"));
}

#[test]
fn deletes_existing_excel_chart_sheet_and_its_package_entries() {
    let mut wb =
        Workbook::from_bytes(include_bytes!("fixtures/WithChartSheet.xlsx").to_vec()).unwrap();
    assert_eq!(wb.sheet_names().last(), Some("Chart2"));
    let removed = [
        CHARTSHEET,
        DRAWING,
        CHART,
        "xl/chartsheets/_rels/sheet1.xml.rels",
        "xl/drawings/_rels/drawing1.xml.rels",
    ];
    for part in removed {
        assert!(wb.package().contains(part), "{part}");
    }
    wb.delete_sheet("Chart2").unwrap();

    let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let sheets = ["Sheet1", "Sheet6", "Sheet5", "Sheet4", "Sheet3", "Sheet2"];
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), sheets);
    assert_eq!(
        app_headings(&wb),
        (
            vec!["Worksheets".into(), "6".into()],
            sheets.map(str::to_owned).to_vec()
        )
    );
    for part in removed {
        assert!(!wb.package().contains(part), "{part}");
        assert!(!chart_xml(&wb, CONTENT_TYPES).contains(part), "{part}");
        assert!(
            wb.package()
                .incoming_relationships(part)
                .unwrap()
                .is_empty(),
            "{part}"
        );
    }
    assert!(!chart_xml(&wb, WORKBOOK_RELS).contains("Id=\"rId7\""));
    assert!(wb.package().contains("xl/pivotTables/pivotTable2.xml"));
}

#[test]
fn chart_sheet_ids_and_structural_operations() {
    let mut wb = data_book();
    wb.add_sheet("Removed", 1).unwrap();
    wb.delete_sheet("Removed").unwrap();
    wb.add_chart_sheet("Plot", &chart_sheet_book(), 0).unwrap();
    let workbook = XmlDocument::parse(&wb.package().read_part("xl/workbook.xml").unwrap()).unwrap();
    let sheets = workbook
        .root()
        .elements()
        .find(|e| e.name().local() == "sheets")
        .unwrap();
    let plot = sheets.elements().next().unwrap();
    assert_eq!(plot.attr(QName::new("", "sheetId")), Some("3"));
    assert_eq!(
        plot.attr(QName::new(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "id"
        )),
        Some("rId6")
    );

    let rewrites = wb.rename_sheet("Sheet1", "Source data").unwrap();
    assert!(
        rewrites
            .iter()
            .any(|edit| edit.part == CHART && edit.before == "Sheet1!$B$2:$B$4")
    );
    assert!(chart_xml(&wb, CHART).contains("<c:f>'Source data'!$B$2:$B$4</c:f>"));
    wb.rename_sheet("Plot", "Renamed").unwrap();
    wb.move_sheet(0, 1).unwrap();
    let mut wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(
        wb.sheet_names().collect::<Vec<_>>(),
        ["Source data", "Renamed"]
    );
    assert_eq!(app_headings(&wb).1, ["Source data", "Renamed"]);

    wb.delete_sheet("Renamed").unwrap();
    let wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["Source data"]);
    assert_eq!(app_headings(&wb).0, ["Worksheets", "1"]);
    for part in [
        CHARTSHEET,
        DRAWING,
        CHART,
        "xl/chartsheets/_rels/sheet1.xml.rels",
        "xl/drawings/_rels/drawing1.xml.rels",
    ] {
        assert!(!wb.package().contains(part), "{part}");
        assert!(!chart_xml(&wb, CONTENT_TYPES).contains(part), "{part}");
    }
    assert!(!chart_xml(&wb, WORKBOOK_RELS).contains("chartsheet"));
}

#[test]
fn chart_sheet_refusals_leave_every_byte() {
    let baseline = data_book().to_bytes().unwrap();
    let chart = chart_sheet_book();
    let missing = Chart::new(ChartType::Column).series(Series::values("Missing!$A$1"));
    let empty = Chart::new(ChartType::Column);
    for (name, position, chart, error) in [
        ("sheet1", 1, &chart, "DuplicateSheetName"),
        ("Illegal/Name", 1, &chart, "InvalidSheetName"),
        ("Plot", 2, &chart, "NoSuchSheet"),
        ("Plot", 1, &missing, "NoSuchSheet"),
        ("Plot", 1, &empty, "InvalidChart"),
    ] {
        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        assert_eq!(
            wb.add_chart_sheet(name, chart, position)
                .unwrap_err()
                .kind(),
            error
        );
        assert_eq!(wb.to_bytes().unwrap(), baseline);
    }
}

#[cfg(feature = "fault-injection")]
#[test]
fn chart_sheet_stale_plan_and_post_apply_faults() {
    use ooxml_xlsx::ApplyStep;
    let baseline = data_book().to_bytes().unwrap();
    let chart = chart_sheet_book();
    let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
    wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
    std::assert_matches!(
        wb.add_chart_sheet("Plot", &chart, 1),
        Err(Error::Core(ooxml_core::Error::RegistryRefused {
            reason: ooxml_core::RegistryRefusal::StalePlan,
            ..
        }))
    );
    assert_eq!(wb.to_bytes().unwrap(), baseline);
    wb.add_chart_sheet("Plot", &chart, 1).unwrap();

    for step in [ApplyStep::StructuralRebuild, ApplyStep::StructuralReindex] {
        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        wb.inject_apply_failure(step);
        std::assert_matches!(
            wb.add_chart_sheet("Plot", &chart, 1),
            Err(Error::Poisoned(_))
        );
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));

        let mut wb = Workbook::from_bytes(baseline.clone()).unwrap();
        wb.inject_apply_panic(step);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wb.add_chart_sheet("Plot", &chart, 1)
            }))
            .is_err()
        );
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));
    }
}

#[test]
#[ignore = "needs a local corpus: OOXML_XLSX_CORPUS=<dir>"]
fn chart_sheet_corpus_sweep() {
    use std::collections::BTreeMap;
    let dir = std::env::var("OOXML_XLSX_CORPUS").expect("OOXML_XLSX_CORPUS");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "xlsx" || ext == "xlsm")
        })
        .collect();
    files.sort();
    let mut results = BTreeMap::new();
    for path in files {
        let input = std::fs::read(&path).unwrap();
        let mut wb = match Workbook::from_bytes(input.clone()) {
            Ok(wb) => wb,
            Err(error) => {
                *results.entry(format!("open {}", error.kind())).or_insert(0) += 1;
                continue;
            }
        };
        // Saving an unedited third-party ZIP may normalize its envelope.
        // Compare both saved archives and the input's original OPC entries.
        let baseline = wb.to_bytes().unwrap();
        let assert_refused = |wb: &Workbook, error: &Error| {
            let saved = wb.to_bytes().unwrap();
            assert!(saved == baseline, "{}: {error}", path.display());
            common::assert_l1_except(&input, &saved, &[]);
        };
        let position = wb.sheet_names().count();
        let first_worksheet = (0..position).find_map(|index| match wb.worksheet_by_index(index) {
            Err(Error::NotAWorksheet(_)) => None,
            result => Some(result.map(|ws| ws.name().replace('\'', "''"))),
        });
        let source = match first_worksheet.unwrap_or(Err(Error::NoVisibleWorksheet)) {
            Ok(source) => source,
            Err(error) => {
                *results
                    .entry(format!("worksheet {}", error.kind()))
                    .or_insert(0) += 1;
                assert_refused(&wb, &error);
                continue;
            }
        };
        let chart = Chart::new(ChartType::Column)
            .series(Series::values(format!("'{source}'!$A$1:$A$3")))
            .title("Sweep");
        let name = (1..)
            .map(|n| format!("Chart sweep {n}"))
            .find(|name| !wb.sheet_names().any(|old| old.eq_ignore_ascii_case(name)))
            .unwrap();
        match wb.add_chart_sheet(&name, &chart, position) {
            Ok(()) => {
                let reopened = Workbook::from_bytes(wb.to_bytes().unwrap())
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                assert_eq!(reopened.sheet_names().last(), Some(name.as_str()));
                assert_new_chart_sheet(&Package::from_bytes(input).unwrap(), &reopened);
                *results.entry("success".into()).or_insert(0) += 1;
            }
            Err(error) => {
                assert_refused(&wb, &error);
                *results.entry(format!("add {}", error.kind())).or_insert(0) += 1;
            }
        }
    }
    println!("chart sheet corpus sweep: {results:?}");
    assert!(!results.is_empty());
}

#[path = "charts/refresh.rs"]
mod refresh;
