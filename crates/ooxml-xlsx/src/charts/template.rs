//! Fixed chart-part and anchor templates in rust_xlsxwriter's element order
//! (ADR-0017 §7.1).
//!
//! Layout facts below cite `rust_xlsxwriter 0.102.0` (`src/chart.rs`,
//! `src/drawing.rs`); deliberate deviations from it are marked.

use std::fmt::Write as _;

use crate::escape::encode;
use crate::images::{Anchor, drawing::anchor_open};

use super::{Chart, ChartType, DataLabels, LegendPosition, Stacking};

pub(crate) const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub(crate) const GRAPHIC_DATA_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub(crate) const CHART_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
pub(crate) const REL_CHART: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";

/// rust_xlsxwriter's fixed axis ids (`write_ax_ids`): each chart part is
/// independent, so constants are indistinguishable from allocation.
const AX1: u32 = 50_010_001;
const AX2: u32 = 50_010_002;

/// How a series marker renders: omitted, or a `c:symbol` value.
pub(crate) enum MarkerXml {
    Omit,
    Symbol(&'static str),
}

/// A series with resolved references and computed caches.
pub(crate) struct PreparedSeries {
    pub values_f: String,
    pub values: Vec<Option<String>>,
    pub categories_f: Option<String>,
    pub categories_numeric: bool,
    pub categories: Vec<Option<String>>,
    pub name_f: Option<String>,
    pub name_cache: Vec<Option<String>>,
    pub name_literal: Option<String>,
    pub marker: MarkerXml,
    pub labels: Option<DataLabels>,
}

/// Text-node escaping (`<`, `>`, `&`, like rust_xlsxwriter's text
/// writer): quotes stay raw, as in `c:f` sheet names.
fn esc(text: &str) -> std::borrow::Cow<'_, str> {
    quick_xml::escape::partial_escape(text)
}

/// A `c:v` carrying cell or caller text: `c:v` is ST_Xstring, so control
/// characters become `_xHHHH_` and literal `_xHHHH_` sequences are
/// protected before XML-escaping (PR #193 round 1, M1).
fn str_value(text: &str) -> String {
    esc(&encode(text)).into_owned()
}

/// The chart title, axis title and pie-legend rich paragraph
/// (`write_title` / `write_axis_title`: `bodyPr`, `lstStyle`, one `p`).
/// Vertical (y axis) titles rotate −90° (`rot="-5400000" vert="horz"`,
/// `write_a_body_pr` with `is_horizontal`). rust_xlsxwriter sets this for
/// every y axis title except column charts, whose initializer omits the
/// flag; column y titles render horizontally there, so this template
/// rotates them like every other type (a deliberate one-attribute
/// deviation, covered by its own assertion).
/// `a:t` is xsd:string rather than ST_Xstring, so titles are refused
/// upstream when XML cannot carry them instead of being encoded.
fn rich_text(xml: &mut String, text: &str, vertical: bool) {
    write!(
        xml,
        "<c:rich><a:bodyPr{}/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr>\
         <a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p></c:rich>",
        if vertical {
            " rot=\"-5400000\" vert=\"horz\""
        } else {
            ""
        },
        esc(text)
    )
    .unwrap();
}

fn title_block(xml: &mut String, text: &str, vertical: bool) {
    xml.push_str("<c:title><c:tx>");
    rich_text(xml, text, vertical);
    xml.push_str("</c:tx><c:layout/><c:overlay val=\"0\"/></c:title>");
}

/// `c:numCache`: `formatCode` is always `General` (ADR-0017 §7.1), `ptCount`
/// covers missing points, and a missing point writes no `pt` — never 0
/// (rust_xlsxwriter writes 0: `write_num_cache`).
fn num_cache(xml: &mut String, points: &[Option<String>]) {
    xml.push_str("<c:numCache><c:formatCode>General</c:formatCode>");
    cache_points(xml, "c:", points);
    xml.push_str("</c:numCache>");
}

fn str_cache(xml: &mut String, points: &[Option<String>]) {
    xml.push_str("<c:strCache>");
    cache_points(xml, "c:", points);
    xml.push_str("</c:strCache>");
}

/// Writes the replaceable children in cache order. Numeric values are
/// already XML-safe, so the shared ST_Xstring escaping leaves them intact.
pub(super) fn cache_points(xml: &mut String, prefix: &str, points: &[Option<String>]) {
    write!(xml, "<{prefix}ptCount val=\"{}\"/>", points.len()).unwrap();
    for (index, point) in points.iter().enumerate() {
        if let Some(value) = point {
            write!(
                xml,
                "<{prefix}pt idx=\"{index}\"><{prefix}v>{}</{prefix}v></{prefix}pt>",
                str_value(value)
            )
            .unwrap();
        }
    }
}

fn num_ref(xml: &mut String, formula: &str, points: &[Option<String>]) {
    write!(xml, "<c:numRef><c:f>{}</c:f>", esc(formula)).unwrap();
    num_cache(xml, points);
    xml.push_str("</c:numRef>");
}

fn str_ref(xml: &mut String, formula: &str, points: &[Option<String>]) {
    write!(xml, "<c:strRef><c:f>{}</c:f>", esc(formula)).unwrap();
    str_cache(xml, points);
    xml.push_str("</c:strRef>");
}

fn data_labels(xml: &mut String, labels: Option<&DataLabels>) {
    // A series label with neither category nor percent still shows values.
    // Chart-level defaults leave labels off until a series opts in.
    let flags = [
        ("showLegendKey", false),
        (
            "showVal",
            labels.is_some_and(|labels| labels.value || (!labels.category && !labels.percent)),
        ),
        ("showCatName", labels.is_some_and(|labels| labels.category)),
        ("showSerName", labels.is_some_and(|labels| labels.series_name)),
        ("showPercent", labels.is_some_and(|labels| labels.percent)),
        ("showBubbleSize", false),
    ];
    xml.push_str("<c:dLbls>");
    for (element, enabled) in flags {
        write!(xml, "<c:{element} val=\"{}\"/>", u8::from(enabled)).unwrap();
    }
    xml.push_str("</c:dLbls>");
}

/// `write_series` order: `idx`, `order`, `tx`, `marker`, `dLbls`, `cat`,
/// `val`. Series titles are always `strRef` (`write_tx_formula`); literal
/// names are `tx/v` (`write_tx_value`).
fn push_series(xml: &mut String, index: usize, series: &PreparedSeries) {
    write!(
        xml,
        "<c:ser><c:idx val=\"{index}\"/><c:order val=\"{index}\"/>"
    )
    .unwrap();
    if let Some(formula) = &series.name_f {
        xml.push_str("<c:tx>");
        str_ref(xml, formula, &series.name_cache);
        xml.push_str("</c:tx>");
    } else if let Some(name) = &series.name_literal {
        write!(xml, "<c:tx><c:v>{}</c:v></c:tx>", str_value(name)).unwrap();
    }
    if let MarkerXml::Symbol(symbol) = &series.marker {
        write!(xml, "<c:marker><c:symbol val=\"{symbol}\"/></c:marker>").unwrap();
    }
    if let Some(labels) = &series.labels {
        data_labels(xml, Some(labels));
    }
    if let Some(formula) = &series.categories_f {
        xml.push_str("<c:cat>");
        if series.categories_numeric {
            num_ref(xml, formula, &series.categories);
        } else {
            str_ref(xml, formula, &series.categories);
        }
        xml.push_str("</c:cat>");
    }
    xml.push_str("<c:val>");
    num_ref(xml, &series.values_f, &series.values);
    xml.push_str("</c:val></c:ser>");
}

/// `CT_ScatterSer` puts `spPr` (a hidden 2.25pt line) before `marker`.
/// Scatter X values are always `c:numRef` (ADR-0017 §7.1), even for text.
fn push_scatter_series(xml: &mut String, index: usize, series: &PreparedSeries) {
    write!(
        xml,
        "<c:ser><c:idx val=\"{index}\"/><c:order val=\"{index}\"/>"
    )
    .unwrap();
    if let Some(formula) = &series.name_f {
        xml.push_str("<c:tx>");
        str_ref(xml, formula, &series.name_cache);
        xml.push_str("</c:tx>");
    } else if let Some(name) = &series.name_literal {
        write!(xml, "<c:tx><c:v>{}</c:v></c:tx>", str_value(name)).unwrap();
    }
    xml.push_str("<c:spPr><a:ln w=\"28575\"><a:noFill/></a:ln></c:spPr>");
    if let MarkerXml::Symbol(symbol) = &series.marker {
        write!(xml, "<c:marker><c:symbol val=\"{symbol}\"/></c:marker>").unwrap();
    }
    if let Some(labels) = &series.labels {
        data_labels(xml, Some(labels));
    }
    // Scatter series always carry categories (checked before building).
    let formula = series.categories_f.as_deref().unwrap_or_default();
    xml.push_str("<c:xVal>");
    num_ref(xml, formula, &series.categories);
    xml.push_str("</c:xVal><c:yVal>");
    num_ref(xml, &series.values_f, &series.values);
    xml.push_str("</c:yVal></c:ser>");
}

/// A category axis (`write_cat_ax`). The title sits after `axPos`.
fn cat_ax(xml: &mut String, pos: &str, title: Option<&str>, vertical: bool) {
    write!(
        xml,
        "<c:catAx><c:axId val=\"{AX1}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
         <c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>"
    )
    .unwrap();
    if let Some(title) = title {
        title_block(xml, title, vertical);
    }
    write!(
        xml,
        "<c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/>\
         <c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"{AX2}\"/><c:crosses val=\"autoZero\"/>\
         <c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/></c:catAx>"
    )
    .unwrap();
}

/// A value axis (`write_val_ax`). Percent stacking renames the number
/// format to `0%` (`default_num_format`).
#[expect(
    clippy::too_many_arguments,
    reason = "one template call per axis; bundling adds indirection"
)]
fn val_ax(
    xml: &mut String,
    id: u32,
    cross: u32,
    pos: &str,
    gridlines: bool,
    title: Option<&str>,
    vertical: bool,
    percent: bool,
    between: &str,
) {
    write!(
        xml,
        "<c:valAx><c:axId val=\"{id}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
         <c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>"
    )
    .unwrap();
    if gridlines {
        xml.push_str("<c:majorGridlines/>");
    }
    if let Some(title) = title {
        title_block(xml, title, vertical);
    }
    write!(
        xml,
        "<c:numFmt formatCode=\"{}\" sourceLinked=\"1\"/>\
         <c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/>\
         <c:tickLblPos val=\"nextTo\"/>\
         <c:crossAx val=\"{cross}\"/><c:crosses val=\"autoZero\"/>\
         <c:crossBetween val=\"{between}\"/></c:valAx>",
        if percent { "0%" } else { "General" }
    )
    .unwrap();
}

fn legend_pos(position: LegendPosition) -> &'static str {
    match position {
        LegendPosition::Top => "t",
        LegendPosition::Bottom => "b",
        LegendPosition::Left => "l",
        LegendPosition::Right => "r",
        LegendPosition::TopRight => "tr",
    }
}

/// Legend position, layout, overlay, and — for pie charts only — the
/// `txPr` with `rtl="0"` that matches Excel's output.
fn push_legend(xml: &mut String, position: LegendPosition, pie: bool) {
    write!(
        xml,
        "<c:legend><c:legendPos val=\"{}\"/><c:layout/><c:overlay val=\"0\"/>",
        legend_pos(position)
    )
    .unwrap();
    if pie {
        xml.push_str(
            "<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr rtl=\"0\"><a:defRPr/></a:pPr>\
             <a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>",
        );
    }
    xml.push_str("</c:legend>");
}

/// Builds the chart part in rust_xlsxwriter's element order. Titles and
/// literals must be non-empty and valid XML text (checked before building).
pub(crate) fn chart_part(
    chart: &Chart,
    title: Option<&str>,
    x_title: Option<&str>,
    y_title: Option<&str>,
    series: &[PreparedSeries],
    print_settings: bool,
) -> String {
    let Chart { ty, stacking, legend, .. } = *chart;
    let mut xml = String::from(
        "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <c:lang val=\"en-US\"/><c:chart>",
    );
    if let Some(title) = title {
        title_block(&mut xml, title, false);
    }
    xml.push_str("<c:plotArea><c:layout/>");
    let grouping = match stacking {
        None => None,
        Some(Stacking::Stacked) => Some("stacked"),
        Some(Stacking::PercentStacked) => Some("percentStacked"),
    };
    let percent = stacking == Some(Stacking::PercentStacked);
    match ty {
        ChartType::Bar | ChartType::Column => {
            let dir = if ty == ChartType::Bar { "bar" } else { "col" };
            write!(
                xml,
                "<c:barChart><c:barDir val=\"{dir}\"/><c:grouping val=\"{}\"/><c:varyColors val=\"0\"/>",
                grouping.unwrap_or("clustered")
            )
            .unwrap();
            for (index, ser) in series.iter().enumerate() {
                push_series(&mut xml, index, ser);
            }
            data_labels(&mut xml, None);
            if stacking.is_some() {
                // Stacked bars and columns overlap fully (`overlap = 100`).
                xml.push_str("<c:overlap val=\"100\"/>");
            }
            write!(
                xml,
                "<c:axId val=\"{AX1}\"/><c:axId val=\"{AX2}\"/></c:barChart>"
            )
            .unwrap();
        }
        ChartType::Line => {
            write!(
                xml,
                "<c:lineChart><c:grouping val=\"{}\"/><c:varyColors val=\"0\"/>",
                grouping.unwrap_or("standard")
            )
            .unwrap();
            for (index, ser) in series.iter().enumerate() {
                push_series(&mut xml, index, ser);
            }
            data_labels(&mut xml, None);
            xml.push_str("<c:marker val=\"1\"/>");
            write!(
                xml,
                "<c:axId val=\"{AX1}\"/><c:axId val=\"{AX2}\"/></c:lineChart>"
            )
            .unwrap();
        }
        ChartType::Area => {
            write!(
                xml,
                "<c:areaChart><c:grouping val=\"{}\"/><c:varyColors val=\"0\"/>",
                grouping.unwrap_or("standard")
            )
            .unwrap();
            for (index, ser) in series.iter().enumerate() {
                push_series(&mut xml, index, ser);
            }
            data_labels(&mut xml, None);
            write!(
                xml,
                "<c:axId val=\"{AX1}\"/><c:axId val=\"{AX2}\"/></c:areaChart>"
            )
            .unwrap();
        }
        ChartType::Pie => {
            xml.push_str("<c:pieChart><c:varyColors val=\"1\"/>");
            for (index, ser) in series.iter().enumerate() {
                push_series(&mut xml, index, ser);
            }
            data_labels(&mut xml, None);
            xml.push_str("<c:firstSliceAng val=\"0\"/></c:pieChart>");
        }
        ChartType::Scatter => {
            xml.push_str(
                "<c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"0\"/>",
            );
            for (index, ser) in series.iter().enumerate() {
                push_scatter_series(&mut xml, index, ser);
            }
            data_labels(&mut xml, None);
            write!(
                xml,
                "<c:axId val=\"{AX1}\"/><c:axId val=\"{AX2}\"/></c:scatterChart>"
            )
            .unwrap();
        }
    }
    match ty {
        // Bars swap the axes: the value axis is horizontal (`initialize_bar_chart`).
        ChartType::Bar => {
            cat_ax(&mut xml, "l", y_title, true);
            val_ax(
                &mut xml, AX2, AX1, "b", true, x_title, false, percent, "between",
            );
        }
        ChartType::Column | ChartType::Line => {
            cat_ax(&mut xml, "b", x_title, false);
            val_ax(
                &mut xml, AX2, AX1, "l", true, y_title, true, percent, "between",
            );
        }
        ChartType::Area => {
            cat_ax(&mut xml, "b", x_title, false);
            val_ax(
                &mut xml, AX2, AX1, "l", true, y_title, true, percent, "midCat",
            );
        }
        ChartType::Scatter => {
            val_ax(
                &mut xml, AX1, AX2, "b", false, x_title, false, false, "midCat",
            );
            val_ax(
                &mut xml, AX2, AX1, "l", true, y_title, true, false, "midCat",
            );
        }
        ChartType::Pie => {}
    }
    xml.push_str("</c:plotArea>");
    if let Some(position) = legend {
        push_legend(&mut xml, position, ty == ChartType::Pie);
    }
    xml.push_str("<c:plotVisOnly val=\"1\"/></c:chart>");
    if print_settings {
        xml.push_str(
            "<c:printSettings><c:headerFooter/>\
             <c:pageMargins b=\"0.75\" l=\"0.7\" r=\"0.7\" t=\"0.75\" header=\"0.3\" footer=\"0.3\"/>\
             <c:pageSetup/></c:printSettings>",
        );
    }
    xml.push_str("</c:chartSpace>");
    xml
}

/// A `graphicFrame` anchor for the chart (rust_xlsxwriter's drawing order:
/// `nvGraphicFramePr`, `xfrm`, `graphic`, `clientData`). The frame name is
/// `Chart {n}` with n = id − 1 (ADR-0017 §2.2).
pub(crate) fn frame_anchor(anchor: &Anchor, extent: (u64, u64), id: u32, rel: &str) -> String {
    let (xml, tag) = anchor_open(anchor, extent);
    frame(xml, tag, id, rel, "<xdr:cNvGraphicFramePr/>")
}

pub(crate) fn absolute_frame((cx, cy): (u64, u64), id: u32, rel: &str) -> String {
    let (xml, tag) = anchor_open(&Anchor::absolute(0, 0, cx, cy), (cx, cy));
    frame(xml, tag, id, rel,
        r#"<xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></xdr:cNvGraphicFramePr>"#,
    )
}

fn frame(mut xml: String, tag: &str, id: u32, rel: &str, frame_pr: &str) -> String {
    write!(
        xml,
        "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr>\
         <xdr:cNvPr id=\"{id}\" name=\"Chart {}\"/>{frame_pr}\
         </xdr:nvGraphicFramePr>\
         <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
         <a:graphic><a:graphicData uri=\"{GRAPHIC_DATA_URI}\">\
         <c:chart xmlns:c=\"{CHART_NS}\" r:id=\"{}\"/>\
         </a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:{tag}>",
        id - 1,
        esc(rel),
    )
    .unwrap();
    xml
}
