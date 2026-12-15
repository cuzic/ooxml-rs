//! Saved two-dimensional chart data (ADR-0027).

use std::collections::HashSet;

use ooxml_core::name::{MC_ALTERNATE_CONTENT, PACKAGE_RELATIONSHIPS_NS, R_NS};
use ooxml_core::opc::{rels_part_name, resolve_target};
use ooxml_core::{ElementSpec, EnumType, EnumValue, Package, QName, RawNode};
use ooxml_schema::{dml, pml};

use crate::read::{ShapeKind, find_by_id, shapes_of};
use crate::{Error, Presentation, Result};

const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const REL_CHART: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const VAL: QName = QName::new("", "val");

const fn c(local: &'static str) -> QName {
    QName::new(CHART_NS, local)
}

/// Stored chart groups and the names of other plot groups, both in document order.
/// Series filtered into chart extensions are outside this view.
#[derive(Clone, Debug, PartialEq)]
pub struct BarChart {
    pub groups: Vec<BarGroup>,
    pub other_plot_groups: Vec<String>,
}

/// A standard two-dimensional bar or column plot group.
#[derive(Clone, Debug, PartialEq)]
pub struct BarGroup {
    pub direction: ChartSetting<dml::BarDirectionValues>,
    pub grouping: Option<ChartSetting<dml::BarGroupingValues>>,
    pub series: Vec<BarSeries>,
}

/// An owned chart enum value, retaining unrecognized lexemes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartSetting<T> {
    Known(T),
    Unknown(String),
}

/// A bar series in XML order. Category and value points align by index.
#[derive(Clone, Debug, PartialEq)]
pub struct BarSeries {
    pub idx: u32,
    pub order: u32,
    pub name: ChartSource,
    pub categories: ChartSource,
    pub values: ChartSource,
}

/// The saved source of one series role.
#[derive(Clone, Debug, PartialEq)]
pub enum ChartSource {
    Absent,
    Ref {
        formula: String,
        cache: Option<ChartCache>,
    },
    Literal(ChartCache),
    Unsupported {
        element: String,
        formula: String,
    },
}

/// Cached points in XML order. Missing indices do not allocate placeholders.
#[derive(Clone, Debug, PartialEq)]
pub enum ChartCache {
    Strings {
        declared_count: Option<u32>,
        points: Vec<ChartPoint<String>>,
    },
    Numbers {
        declared_count: Option<u32>,
        format_code: Option<String>,
        points: Vec<ChartPoint<ChartNumber>>,
    },
}

/// One explicitly stored cache point.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint<T> {
    pub idx: u32,
    pub value: T,
}

/// An XML-decoded number string and its finite numeric projection.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartNumber {
    pub raw: String,
    pub value: f64,
    pub format_code: Option<String>,
}

impl Presentation {
    /// Read saved bar-chart series data from a graphic frame on a logical slide.
    /// Source formulas are returned verbatim and are never evaluated.
    pub fn bar_chart(&mut self, slide: usize, frame_id: u32) -> Result<BarChart> {
        let (_, part) = self.entry(slide)?;
        let doc = self.pkg.xml_part(&part)?;
        let shape = find_by_id(shapes_of(doc), frame_id)?.ok_or(Error::ShapeNotFound)?;
        if *shape.kind() == ShapeKind::AlternateContent {
            return Err(Error::InsideAlternateContent);
        }
        let id = frame_chart_id(shape.raw())?.to_owned();
        let target = chart_target(&mut self.pkg, &part, &id)?;
        let chart = self
            .pkg
            .xml_part(&target)
            .map_err(|_| Error::ChartPartUnavailable)?;
        read_chart(chart.root())
    }
}

fn frame_chart_id(frame: &RawNode) -> Result<&str> {
    if !frame.is(pml::GraphicFrame::QNAME) {
        return Err(Error::NotAChart);
    }
    let pml = pml::GraphicFrame::QNAME.ns;
    let drawing = dml::Graphic::QNAME.ns;
    if frame
        .elements()
        .any(|node| node.name().ns() != pml && node.name().ns() != drawing)
    {
        return Err(unsupported("foreign child on chart frame path"));
    }
    let graphic = sole(frame, dml::Graphic::QNAME).ok_or(Error::NotAChart)?;
    if graphic.elements().any(|node| node.name().ns() != drawing) {
        return Err(unsupported("foreign child on chart graphic path"));
    }
    let data = sole(graphic, dml::GraphicData::QNAME)
        .filter(|data| data.attr(QName::new("", "uri")) == Some(CHART_NS))
        .ok_or(Error::NotAChart)?;
    validate_scope(data)?;
    let chart = sole(data, c("chart")).ok_or(Error::NotAChart)?;
    let id = chart
        .attr(QName::new(R_NS, "id"))
        .filter(|id| !id.is_empty())
        .ok_or(Error::NotAChart)?;
    validate_scope(chart)?;
    Ok(id)
}

fn chart_target(package: &mut Package, part: &str, id: &str) -> Result<String> {
    let error = || Error::ChartPartUnavailable;
    let rels_name = rels_part_name(Some(part));
    let rels_name = package.part_name(&rels_name).ok_or_else(error)?.to_owned();
    let doc = package.xml_part(&rels_name).map_err(|_| error())?;
    let root = doc.root();
    if !root.is(QName::new(PACKAGE_RELATIONSHIPS_NS, "Relationships")) {
        return Err(error());
    }
    let rel_name = QName::new(PACKAGE_RELATIONSHIPS_NS, "Relationship");
    let mut matches = root
        .elements()
        .filter(|rel| rel.is(rel_name) && rel.attr(QName::new("", "Id")) == Some(id));
    let rel = matches.next().ok_or_else(error)?;
    if matches.next().is_some()
        || rel.attr(QName::new("", "Type")) != Some(REL_CHART)
        || rel.elements().next().is_some()
        || !matches!(
            rel.attr(QName::new("", "TargetMode")),
            None | Some("Internal")
        )
    {
        return Err(error());
    }
    let target = rel
        .attr(QName::new("", "Target"))
        .filter(|target| !target.is_empty())
        .ok_or_else(error)?;
    let resolved = resolve_target(Some(part), target);
    drop(matches);
    package
        .part_name(&resolved)
        .map(str::to_owned)
        .ok_or_else(error)
}

fn sole(node: &RawNode, name: QName) -> Option<&RawNode> {
    let mut matches = node.elements().filter(|child| child.is(name));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

#[derive(Clone, Copy, Default)]
struct Location {
    group: Option<usize>,
    series: Option<usize>,
    role: Option<&'static str>,
}

impl Location {
    fn malformed(self, reason: &'static str) -> Error {
        Error::ChartCacheMalformed {
            group: self.group,
            series: self.series,
            role: self.role,
            reason,
        }
    }
}

fn child<'a>(
    node: &'a RawNode,
    local: &'static str,
    required: bool,
    at: Location,
) -> Result<Option<&'a RawNode>> {
    let mut matches = node.elements().filter(|e| e.is(c(local)));
    let first = matches.next();
    if (required && first.is_none()) || matches.next().is_some() {
        return Err(at.malformed(local));
    }
    Ok(first)
}

fn unsupported(reason: &str) -> Error {
    Error::UnsupportedContent(reason.into())
}

fn validate_scope(node: &RawNode) -> Result<()> {
    if node.elements().any(|e| e.name().ns() != CHART_NS) {
        return Err(unsupported(
            "foreign or AlternateContent child on chart data path",
        ));
    }
    Ok(())
}

fn has_chart(node: &RawNode) -> bool {
    node.is(c("chart")) || node.elements().any(has_chart)
}

fn read_chart(root: &RawNode) -> Result<BarChart> {
    if !root.is(c("chartSpace")) {
        return Err(unsupported("expected Transitional chartSpace"));
    }
    if root
        .elements()
        .any(|e| e.is(MC_ALTERNATE_CONTENT) && has_chart(e))
    {
        return Err(unsupported("AlternateContent contains chart data"));
    }
    let at = Location::default();
    let chart = child(root, "chart", true, at)?.expect("required chart");
    validate_scope(chart)?;
    let plot = child(chart, "plotArea", true, at)?.expect("required plot area");
    validate_scope(plot)?;
    let mut groups = Vec::new();
    let mut other_plot_groups = Vec::new();
    for element in plot.elements() {
        match element.name().local() {
            "barChart" => groups.push(read_group(
                element,
                Location {
                    group: Some(groups.len()),
                    ..at
                },
            )?),
            kind @ ("areaChart" | "area3DChart" | "lineChart" | "line3DChart" | "stockChart"
            | "radarChart" | "scatterChart" | "pieChart" | "pie3DChart"
            | "doughnutChart" | "bar3DChart" | "ofPieChart" | "surfaceChart"
            | "surface3DChart" | "bubbleChart") => {
                other_plot_groups.push(kind.to_owned());
            }
            _ => {}
        }
    }
    if groups.is_empty() {
        return Err(unsupported("no standard two-dimensional bar group"));
    }
    Ok(BarChart {
        groups,
        other_plot_groups,
    })
}

fn setting<T: EnumType>(node: &RawNode, default: &str, at: Location) -> Result<ChartSetting<T>> {
    validate_scope(node)?;
    if node.elements().next().is_some() {
        return Err(at.malformed("enum element has children"));
    }
    Ok(
        match EnumValue::from_raw(node.attr(VAL).unwrap_or(default)) {
            EnumValue::Known(value) => ChartSetting::Known(value),
            EnumValue::Unknown(raw) => ChartSetting::Unknown(raw.to_owned()),
        },
    )
}

fn read_group(node: &RawNode, at: Location) -> Result<BarGroup> {
    validate_scope(node)?;
    let direction = setting(
        child(node, "barDir", true, at)?.expect("required direction"),
        "col",
        at,
    )?;
    let grouping = child(node, "grouping", false, at)?
        .map(|node| setting(node, "clustered", at))
        .transpose()?;
    let series = node
        .elements()
        .filter(|node| node.is(c("ser")))
        .enumerate()
        .map(|(i, node)| {
            read_series(
                node,
                Location {
                    series: Some(i),
                    ..at
                },
            )
        })
        .collect::<Result<_>>()?;
    Ok(BarGroup {
        direction,
        grouping,
        series,
    })
}

fn unsigned(value: Option<&str>, at: Location, reason: &'static str) -> Result<u32> {
    value
        .filter(|v| digits(v))
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| at.malformed(reason))
}

fn scalar_attr(parent: &RawNode, local: &'static str, at: Location) -> Result<Option<u32>> {
    child(parent, local, matches!(local, "idx" | "order"), at)?
        .map(|node| {
            if node.elements().next().is_some() {
                return Err(at.malformed(local));
            }
            unsigned(node.attr(VAL), at, local)
        })
        .transpose()
}

fn read_series(node: &RawNode, at: Location) -> Result<BarSeries> {
    validate_scope(node)?;
    Ok(BarSeries {
        idx: scalar_attr(node, "idx", at)?.expect("required series index"),
        order: scalar_attr(node, "order", at)?.expect("required series order"),
        name: read_source(
            node,
            Location {
                role: Some("tx"),
                ..at
            },
        )?,
        categories: read_source(
            node,
            Location {
                role: Some("cat"),
                ..at
            },
        )?,
        values: read_source(
            node,
            Location {
                role: Some("val"),
                ..at
            },
        )?,
    })
}

fn read_source(series: &RawNode, at: Location) -> Result<ChartSource> {
    let role = at.role.expect("source has a role");
    let Some(node) = child(series, role, false, at)? else {
        return Ok(ChartSource::Absent);
    };
    validate_scope(node)?;
    let mut variants = node.elements();
    let source = variants
        .next()
        .ok_or_else(|| at.malformed("missing data source"))?;
    if variants.next().is_some() {
        return Err(at.malformed("multiple data sources"));
    }
    let variant = source.name().local();
    match (role, variant) {
        ("tx", "v") => Ok(ChartSource::Literal(ChartCache::Strings {
            declared_count: None,
            points: vec![ChartPoint {
                idx: 0,
                value: text(source, at)?,
            }],
        })),
        ("cat", "strLit") => Ok(ChartSource::Literal(read_cache(source, false, at)?)),
        ("cat" | "val", "numLit") => Ok(ChartSource::Literal(read_cache(source, true, at)?)),
        ("tx" | "cat", "strRef") | ("cat" | "val", "numRef") | ("cat", "multiLvlStrRef") => {
            read_reference(source, variant, at)
        }
        _ => Err(at.malformed("incompatible data source")),
    }
}

fn read_reference(node: &RawNode, variant: &str, at: Location) -> Result<ChartSource> {
    validate_scope(node)?;
    let field = match variant {
        "strRef" => "strCache",
        "numRef" => "numCache",
        _ => "multiLvlStrCache",
    };
    if node
        .elements()
        .any(|node| !matches!(node.name().local(), "f" | "extLst") && !node.is(c(field)))
    {
        return Err(at.malformed("incompatible reference child"));
    }
    let formula = text(child(node, "f", true, at)?.expect("required formula"), at)?;
    let cache = child(node, field, false, at)?;
    if variant == "multiLvlStrRef" {
        return Ok(ChartSource::Unsupported {
            element: variant.to_owned(),
            formula,
        });
    }
    let cache = cache
        .map(|node| read_cache(node, variant == "numRef", at))
        .transpose()?;
    Ok(ChartSource::Ref { formula, cache })
}

fn text(node: &RawNode, at: Location) -> Result<String> {
    validate_scope(node)?;
    if node.elements().next().is_some() {
        return Err(at.malformed("text value has element children"));
    }
    Ok(node.text().into_owned())
}

fn read_cache(node: &RawNode, numeric: bool, at: Location) -> Result<ChartCache> {
    validate_scope(node)?;
    if node.elements().any(|e| match e.name().local() {
        "formatCode" => !numeric,
        "ptCount" | "pt" | "extLst" => false,
        _ => true,
    }) {
        return Err(at.malformed("incompatible cache child"));
    }
    let declared_count = scalar_attr(node, "ptCount", at)?;
    let format_code = child(node, "formatCode", false, at)?
        .map(|node| text(node, at))
        .transpose()?;
    let mut indices = HashSet::new();
    let points = node.elements().filter(|p| p.is(c("pt"))).map(|point| {
        validate_scope(point)?;
        let idx = unsigned(point.attr(QName::new("", "idx")), at, "point index")?;
        if !indices.insert(idx) || declared_count.is_some_and(|count| idx >= count) {
            return Err(at.malformed("duplicate or out-of-range point index"));
        }
        let value = child(point, "v", true, at)?.expect("required cache point value");
        if point.elements().any(|node| !node.is(c("v"))) {
            return Err(at.malformed("incompatible cache point child"));
        }
        Ok(ChartPoint {
            idx,
            value: (
                text(value, at)?,
                point.attr(QName::new("", "formatCode")).map(str::to_owned),
            ),
        })
    });
    if numeric {
        Ok(ChartCache::Numbers {
            declared_count,
            format_code,
            points: points
                .map(|point| {
                    let ChartPoint {
                        idx,
                        value: (raw, format_code),
                    } = point?;
                    let value = number(&raw).ok_or_else(|| at.malformed("invalid chart number"))?;
                    Ok(ChartPoint {
                        idx,
                        value: ChartNumber {
                            raw,
                            value,
                            format_code,
                        },
                    })
                })
                .collect::<Result<_>>()?,
        })
    } else {
        Ok(ChartCache::Strings {
            declared_count,
            points: points
                .map(|point| {
                    let ChartPoint {
                        idx,
                        value: (value, _),
                    } = point?;
                    Ok(ChartPoint { idx, value })
                })
                .collect::<Result<_>>()?,
        })
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn magnitude(text: &str) -> &str {
    text.strip_prefix(['+', '-']).unwrap_or(text)
}

fn number(text: &str) -> Option<f64> {
    let mantissa = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) if digits(magnitude(exponent)) => mantissa,
        Some(_) => return None,
        None => text,
    };
    let mantissa = magnitude(mantissa);
    let valid = mantissa.split_once('.').map_or_else(
        || digits(mantissa),
        |(whole, fraction)| {
            (digits(whole) && (fraction.is_empty() || digits(fraction)))
                || (whole.is_empty() && digits(fraction))
        },
    );
    valid
        .then(|| text.parse::<f64>().ok().filter(|value| value.is_finite()))
        .flatten()
}
