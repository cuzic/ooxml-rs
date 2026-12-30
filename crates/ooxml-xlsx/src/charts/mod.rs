//! Worksheet charts and chart sheets (ADR-0017 §7.1 and §7.4).
//!
//! ```rust
//! # fn main() -> ooxml_xlsx::Result<()> {
//! # let mut wb = ooxml_xlsx::Workbook::new()?;
//! # let mut ws = wb.worksheet()?;
//! # ws.write_string(0, 0, "a")?;
//! # ws.write_number(1, 1, 2.0)?;
//! use ooxml_xlsx::{Anchor, CellIndex, Chart, ChartType, Series};
//! let chart = Chart::new(ChartType::Column)
//!     .series(
//!         Series::values("Sheet1!$B$2:$B$6")
//!             .categories("Sheet1!$A$2:$A$6")
//!             .name("Sheet1!$B$1"),
//!     )
//!     .title("Sales");
//! ws.insert_chart(
//!     Anchor::two_cell(CellIndex::parse("D2")?, CellIndex::parse("H12")?),
//!     &chart,
//! )?;
//! # Ok(()) }
//! ```

mod refresh;
mod source;
mod template;

use ooxml_core::{NsDecl, PartNameRequest, QName, RegistryPlan, Target, XmlDocument};
use ooxml_schema::sml;

use crate::error::{Error, Result};
use crate::images::{
    Anchor, Marker, Size, drawing_document, drawing_target, mark_shapes_scanned, part_error,
    record_shape, shape_max,
};
use crate::reference::CellIndex;
use crate::workbook::{ApplyStep, Workbook};
use crate::worksheet::Worksheet;

use template::{CHART_TYPE, REL_CHART};

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_DRAWING: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const DRAWING_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const REL_NS: [NsDecl<'static>; 1] = [NsDecl::new("r", R)];

/// A chart type (ADR-0017 §7.1). Columns are bars with `barDir="col"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChartType {
    /// Horizontal bars.
    Bar,
    /// Vertical bars.
    Column,
    /// Lines with markers off by default.
    Line,
    /// Pie slices (no axes).
    Pie,
    /// X/Y points (both axes are value axes).
    Scatter,
    /// Filled areas.
    Area,
}

/// Bar, column, line and area grouping. Pie and scatter charts refuse it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stacking {
    /// Values stack (`grouping="stacked"`).
    Stacked,
    /// Values stack to 100% (`grouping="percentStacked"`, value axis in %).
    PercentStacked,
}

/// A legend position. The default is `Right`; see [`Chart::hide_legend`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LegendPosition {
    /// Above the plot area.
    Top,
    /// Below the plot area.
    Bottom,
    /// Left of the plot area.
    Left,
    /// Right of the plot area.
    Right,
    /// Top right corner.
    TopRight,
}

/// A series marker symbol. Only line and scatter series accept markers
/// other than [`ChartMarker::Automatic`]; other chart types refuse them
/// (`c:ser` has no `c:marker` there, ECMA-376 `CT_BarSer`/`CT_PieSer`/
/// `CT_AreaSer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChartMarker {
    /// No marker element (Excel's automatic markers).
    Automatic,
    /// Explicitly no marker.
    None,
    /// Circle.
    Circle,
    /// Long dash.
    Dash,
    /// Diamond.
    Diamond,
    /// Short dash (a dot).
    Dot,
    /// Plus sign.
    Plus,
    /// Square.
    Square,
    /// Star.
    Star,
    /// Triangle.
    Triangle,
    /// X.
    X,
}

impl ChartMarker {
    fn symbol(self) -> &'static str {
        match self {
            Self::Automatic => unreachable!("automatic markers omit the element"),
            Self::None => "none",
            Self::Circle => "circle",
            Self::Dash => "dash",
            Self::Diamond => "diamond",
            Self::Dot => "dot",
            Self::Plus => "plus",
            Self::Square => "square",
            Self::Star => "star",
            Self::Triangle => "triangle",
            Self::X => "x",
        }
    }
}

/// Data labels for one series. A label with neither category nor percent
/// flags still shows values (rust_xlsxwriter's default).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DataLabels {
    pub(crate) value: bool,
    pub(crate) category: bool,
    pub(crate) series_name: bool,
    pub(crate) percent: bool,
}

impl DataLabels {
    /// Labels showing values (see the type documentation for the default).
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows the point values.
    pub fn value(mut self) -> Self {
        self.value = true;
        self
    }

    /// Shows the category names.
    pub fn category(mut self) -> Self {
        self.category = true;
        self
    }

    /// Shows the series names.
    pub fn series_name(mut self) -> Self {
        self.series_name = true;
        self
    }

    /// Shows percentages.
    pub fn percent(mut self) -> Self {
        self.percent = true;
        self
    }
}

/// One data series: values (required), categories, and a name that is
/// either a sheet-qualified A1 reference or literal text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Series {
    values: String,
    categories: Option<String>,
    name: Option<String>,
    marker: Option<ChartMarker>,
    labels: Option<DataLabels>,
}

impl Series {
    /// A series over a sheet-qualified A1 range (`Sheet1!$B$2:$B$6`).
    pub fn values(values: impl Into<String>) -> Self {
        Self {
            values: values.into(),
            categories: None,
            name: None,
            marker: None,
            labels: None,
        }
    }

    /// The category (or, for scatter, X) range.
    pub fn categories(mut self, categories: impl Into<String>) -> Self {
        self.categories = Some(categories.into());
        self
    }

    /// The series name: a sheet-qualified A1 reference, or literal text.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The point marker. On bar, column, pie and area series only
    /// [`ChartMarker::Automatic`] is accepted; any other marker refuses
    /// the insertion.
    pub fn marker(mut self, marker: ChartMarker) -> Self {
        self.marker = Some(marker);
        self
    }

    /// The data labels.
    pub fn data_labels(mut self, labels: DataLabels) -> Self {
        self.labels = Some(labels);
        self
    }
}

/// A chart definition: a type, one or more series, and display options.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Chart {
    ty: ChartType,
    series: Vec<Series>,
    title: Option<String>,
    legend: Option<LegendPosition>,
    x_title: Option<String>,
    y_title: Option<String>,
    stacking: Option<Stacking>,
}

impl Chart {
    /// A chart of the given type with no series yet.
    pub fn new(ty: ChartType) -> Self {
        Self {
            ty,
            series: Vec::new(),
            title: None,
            legend: Some(LegendPosition::Right),
            x_title: None,
            y_title: None,
            stacking: None,
        }
    }

    /// Appends a series.
    pub fn series(mut self, series: Series) -> Self {
        self.series.push(series);
        self
    }

    /// The chart title (literal text; empty titles are omitted).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Moves the legend (default: right).
    pub fn legend_position(mut self, position: LegendPosition) -> Self {
        self.legend = Some(position);
        self
    }

    /// Hides the legend.
    pub fn hide_legend(mut self) -> Self {
        self.legend = None;
        self
    }

    /// The horizontal axis title (the value axis on bar charts).
    pub fn x_axis_title(mut self, title: impl Into<String>) -> Self {
        self.x_title = Some(title.into());
        self
    }

    /// The vertical axis title (the category axis on bar charts).
    pub fn y_axis_title(mut self, title: impl Into<String>) -> Self {
        self.y_title = Some(title.into());
        self
    }

    /// Stacks bar, column, line and area series.
    pub fn stacking(mut self, stacking: Stacking) -> Self {
        self.stacking = Some(stacking);
        self
    }
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::InvalidChart {
        reason: reason.into(),
    }
}

/// Validates the anchor and returns the one-cell/absolute extent. Charts
/// have no natural size, so `Size::Natural` is refused; the remaining
/// rules mirror picture anchors.
fn chart_extent(anchor: &Anchor) -> Result<(u64, u64)> {
    let coord = |value: i64| value.unsigned_abs() <= crate::images::MAX_EMU;
    let marker =
        |m: Marker| CellIndex::new(m.cell.row, m.cell.col).is_ok() && coord(m.x) && coord(m.y);
    let extent = match anchor {
        Anchor::OneCell { from, size } if marker(*from) => match size {
            Size::Natural => {
                return Err(invalid(
                    "a one-cell chart anchor needs an explicit size (Size::Emu)",
                ));
            }
            Size::Emu { width, height } => (*width, *height),
        },
        Anchor::TwoCell { from, to, .. }
            if marker(*from)
                && marker(*to)
                && (from.cell.row, from.y) <= (to.cell.row, to.y)
                && (from.cell.col, from.x) <= (to.cell.col, to.x)
                && from != to =>
        {
            (0, 0)
        }
        Anchor::Absolute {
            width,
            height,
            x,
            y,
        } if coord(*x) && coord(*y) => (*width, *height),
        _ => return Err(invalid("invalid chart anchor")),
    };
    if !matches!(anchor, Anchor::TwoCell { .. }) && !crate::images::valid_extent(extent.0, extent.1)
    {
        return Err(invalid("invalid chart anchor"));
    }
    Ok(extent)
}

/// An empty title or name writes no element; anything else must be valid
/// XML text.
fn clean_text(text: &str, what: &str) -> Result<Option<String>> {
    if text.is_empty() {
        return Ok(None);
    }
    if ooxml_core::value::first_invalid_xml_char(text).is_some() {
        return Err(invalid(format!(
            "{what} contains characters XML cannot carry"
        )));
    }
    Ok(Some(text.to_owned()))
}

fn resolve_marker(ty: ChartType, marker: Option<ChartMarker>) -> template::MarkerXml {
    match marker {
        // Line series default to no markers (rust_xlsxwriter `add_series`).
        None if ty == ChartType::Line => template::MarkerXml::Symbol("none"),
        None => template::MarkerXml::Omit,
        Some(ChartMarker::Automatic) => template::MarkerXml::Omit,
        Some(marker) => template::MarkerXml::Symbol(marker.symbol()),
    }
}

struct Prepared {
    xml: String,
    extent: (u64, u64),
}

/// Operation-local R3 inputs. The caller can distinguish a projection
/// failure from a refusal of the chart definition.
pub struct ChartCacheInputs<'a> {
    pub(crate) inputs: Result<crate::journal::commit::CalcInputs>,
    pub(crate) projection_failed: &'a std::cell::Cell<bool>,
}

/// Validates the definition, resolves every reference, and builds the
/// chart part. Everything that can refuse does so here, before the plan.
fn prepare(
    wb: &mut Workbook,
    anchor: Option<&Anchor>,
    chart: &Chart,
    inputs: Option<ChartCacheInputs<'_>>,
) -> Result<Prepared> {
    if chart.series.is_empty() {
        return Err(invalid("a chart needs at least one series"));
    }
    if chart.stacking.is_some() && matches!(chart.ty, ChartType::Pie | ChartType::Scatter) {
        return Err(invalid("only bar, column, line and area charts stack"));
    }
    // Empty titles write no element, so only non-empty ones refuse on pie.
    let wants_title = |title: &Option<String>| title.as_deref().is_some_and(|t| !t.is_empty());
    if matches!(chart.ty, ChartType::Pie)
        && (wants_title(&chart.x_title) || wants_title(&chart.y_title))
    {
        return Err(invalid("pie charts have no axes to title"));
    }
    let extent = anchor.map(chart_extent).transpose()?.unwrap_or((9_308_969, 6_078_325));
    let title = chart
        .title
        .as_deref()
        .map(|t| clean_text(t, "chart title"))
        .transpose()?
        .flatten();
    let x_title = chart
        .x_title
        .as_deref()
        .map(|t| clean_text(t, "axis title"))
        .transpose()?
        .flatten();
    let y_title = chart
        .y_title
        .as_deref()
        .map(|t| clean_text(t, "axis title"))
        .transpose()?
        .flatten();
    if chart.ty == ChartType::Scatter
        && chart
            .series
            .iter()
            .any(|series| series.categories.is_none())
    {
        // rust_xlsxwriter refuses scatter series without X values (`validate`).
        return Err(invalid("scatter series need categories for their X values"));
    }
    let inputs = inputs
        .map(|input| {
            let result = input.inputs.inspect_err(|_| input.projection_failed.set(true));
            result.map(|inputs| (inputs, input.projection_failed))
        })
        .transpose()?;
    let date1904 = wb.date1904()?;
    let mask = source::CacheMask::new(
        wb,
        inputs.as_ref().map(|(inputs, failed)| (inputs.as_edit(), *failed)),
    );
    let mut prepared = Vec::with_capacity(chart.series.len());
    for series in &chart.series {
        // Only line and scatter series carry c:marker (PR #193 round 1, M2).
        if matches!(
            chart.ty,
            ChartType::Bar | ChartType::Column | ChartType::Pie | ChartType::Area
        ) && matches!(series.marker, Some(marker) if marker != ChartMarker::Automatic)
        {
            return Err(invalid(
                "only line and scatter series accept markers other than Automatic",
            ));
        }
        let values = source::parse_ref(wb, &series.values)?;
        let values_data = mask.read_range(wb, values.sheet, values.range)?;
        let values_cache: Vec<Option<String>> = values_data
            .iter()
            .map(|datum| source::num_point(datum, date1904))
            .collect();
        let (categories_f, categories_numeric, categories) = match &series.categories {
            None => (None, false, Vec::new()),
            Some(categories) => {
                let parsed = source::parse_ref(wb, categories)?;
                let data = mask.read_range(wb, parsed.sheet, parsed.range)?;
                let numeric =
                    chart.ty != ChartType::Scatter && data.iter().all(source::is_numeric_or_date);
                let cache: Vec<Option<String>> = data
                    .iter()
                    .map(|datum| {
                        if numeric {
                            source::num_point(datum, date1904)
                        } else if chart.ty == ChartType::Scatter {
                            // Scatter X values are always numeric points.
                            source::num_point(datum, date1904)
                        } else {
                            source::str_point(datum)
                        }
                    })
                    .collect();
                (Some(parsed.formula), numeric, cache)
            }
        };
        let (name_f, name_cache, name_literal) = match &series.name {
            None => (None, Vec::new(), None),
            Some(name) => match source::parse_ref(wb, name) {
                Ok(parsed) => {
                    let data = mask.read_range(wb, parsed.sheet, parsed.range)?;
                    let cache = data.iter().map(source::str_point).collect();
                    (Some(parsed.formula), cache, None)
                }
                // Anything that is not a sheet-qualified reference is a
                // literal series name (rust_xlsxwriter `ChartTitle::set_name`).
                Err(Error::InvalidFormula { .. }) => {
                    (None, Vec::new(), clean_text(name, "series name")?)
                }
                Err(error @ (Error::NoSuchSheet(_) | Error::NotAWorksheet(_))) => {
                    return Err(error);
                }
                Err(error) => return Err(error),
            },
        };
        prepared.push(template::PreparedSeries {
            values_f: values.formula,
            values: values_cache,
            categories_f,
            categories_numeric,
            categories,
            name_f,
            name_cache,
            name_literal,
            marker: resolve_marker(chart.ty, series.marker),
            labels: series.labels.clone(),
        });
    }
    let xml = template::chart_part(
        chart,
        title.as_deref(),
        x_title.as_deref(),
        y_title.as_deref(),
        &prepared,
        anchor.is_some(),
    );
    Ok(Prepared { xml, extent })
}

pub(crate) const CHARTSHEET_ROOT: &str =
    r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#;

pub(crate) struct ChartSheet {
    prepared: Prepared,
    shape_id: u32,
}

impl ChartSheet {
    pub(crate) fn prepare(
        wb: &mut Workbook,
        chart: &Chart,
        inputs: Option<ChartCacheInputs<'_>>,
    ) -> Result<Self> {
        Ok(Self {
            prepared: prepare(wb, None, chart, inputs)?,
            shape_id: crate::images::drawing_shape_max(None) + 1,
        })
    }

    pub(crate) fn stage(self, wb: &Workbook, plan: &mut RegistryPlan, sheet: &str) -> Result<()> {
        let drawing = plan.add_part(
            &wb.pkg,
            PartNameRequest::Numbered("xl/drawings/drawing{}.xml".into()),
            DRAWING_TYPE,
            crate::images::drawing::append(None, "").into_bytes(),
        )?;
        let chart_rel = stage_chart_part(wb, plan, &drawing, self.prepared.xml)?;
        let anchor = template::absolute_frame(self.prepared.extent, self.shape_id, &chart_rel);
        let drawing_xml = crate::images::drawing::append(None, &anchor);
        plan.stage_part(&wb.pkg, &drawing, XmlDocument::parse(drawing_xml.as_bytes())?)?;
        let drawing_rel = plan.add_relationship(&wb.pkg, Some(sheet), REL_DRAWING, Target::Part(drawing))?;
        let sheet_xml = format!(
            r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{R}"><sheetPr/><sheetViews><sheetView workbookViewId="0" zoomToFit="1"/></sheetViews><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><drawing r:id="{drawing_rel}"/></chartsheet>"#,
        );
        plan.stage_part(&wb.pkg, sheet, XmlDocument::parse(sheet_xml.as_bytes())?)?;
        Ok(())
    }
}

fn stage_chart_part(wb: &Workbook, plan: &mut RegistryPlan, drawing: &str, xml: String) -> Result<String> {
    let chart_part = plan.add_part(
        &wb.pkg,
        PartNameRequest::Numbered("xl/charts/chart{}.xml".into()),
        CHART_TYPE,
        xml.into_bytes(),
    )?;
    Ok(plan.add_relationship(&wb.pkg, Some(drawing), REL_CHART, Target::Part(chart_part))?)
}

impl Worksheet<'_> {
    /// Inserts a chart above the existing drawing objects and returns its
    /// shape id. The anchor follows the picture rules, except one-cell
    /// anchors need an explicit size.
    pub fn insert_chart(&mut self, anchor: Anchor, chart: &Chart) -> Result<u32> {
        let wb = &mut *self.wb;
        wb.check_editable()?;
        let sheet = wb.sheets[self.sheet].part.clone().expect("worksheet");
        let prepared = prepare(wb, Some(&anchor), chart, None)?;
        let target = drawing_target(&mut wb.pkg, &sheet)?;
        let existing = target
            .as_deref()
            .map(|part| drawing_document(&mut wb.pkg, part))
            .transpose()?;
        let id = shape_max(wb, &sheet, existing.as_ref())?
            .checked_add(1)
            .ok_or_else(|| part_error(&sheet, "shape id exhausted"))?;
        if target.is_none() {
            wb.pkg
                .xml_part_mut(&sheet)?
                .lens_mut::<sml::Worksheet>()?
                .check_insert_with_ns::<sml::Drawing>(&REL_NS)?;
        }
        let mut plan = RegistryPlan::new(&wb.pkg);
        let (part, sheet_rel) = if let Some(part) = target {
            (part, None)
        } else {
            let part = plan.add_part(
                &wb.pkg,
                PartNameRequest::Numbered("xl/drawings/drawing{}.xml".into()),
                DRAWING_TYPE,
                "<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"/>"
                    .as_bytes()
                    .to_vec(),
            )?;
            let rel = plan.add_relationship(
                &wb.pkg,
                Some(&sheet),
                REL_DRAWING,
                Target::Part(part.clone()),
            )?;
            (part, Some(rel))
        };
        let chart_rel = stage_chart_part(wb, &mut plan, &part, prepared.xml)?;
        let anchor_xml = template::frame_anchor(&anchor, prepared.extent, id, &chart_rel);
        let drawing = crate::images::drawing::append(existing.as_ref(), &anchor_xml);
        let drawing = XmlDocument::parse_with(drawing.as_bytes(), &wb.pkg.parse_options())?;
        plan.stage_part(&wb.pkg, &part, drawing)?;
        wb.apply_registry_edit(plan, |wb| {
            if let Some(rel) = sheet_rel {
                wb.fault_point(ApplyStep::ChartDrawing)?;
                let doc = wb.pkg.xml_part_mut(&sheet)?;
                doc.lens_mut::<sml::Worksheet>()?
                    .insert_with_ns::<sml::Drawing>(&REL_NS)?
                    .set_attr(QName::new(R, "id"), &rel)?;
            }
            mark_shapes_scanned(wb, &sheet);
            record_shape(wb, &sheet, id);
            Ok(())
        })?;
        Ok(id)
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl<'a> ChartCacheInputs<'a> {
    #[doc(hidden)]
    pub fn ts_new(inputs: Result<crate::journal::commit::CalcInputs>, projection_failed: &'a std::cell::Cell<bool>) -> Self {
        Self { inputs, projection_failed }
    }
}
