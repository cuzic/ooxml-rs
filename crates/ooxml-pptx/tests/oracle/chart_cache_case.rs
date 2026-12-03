use std::path::Path;

use ooxml_core::Package;
use ooxml_pptx::{ChartCache, ChartSource, Presentation};
use serde_json::{Value, json};

const PART: &str = "ppt/charts/chart1.xml";

fn source(source: ChartSource) -> Value {
    match source {
        ChartSource::Absent => Value::Null,
        ChartSource::Ref { formula, cache } => {
            json!({"formula": formula, "cache": cache.map(cache_json)})
        }
        ChartSource::Literal(cache) => json!({"literal": cache_json(cache)}),
        ChartSource::Unsupported { element, formula } => {
            json!({"unsupported": element, "formula": formula})
        }
    }
}

fn cache_json(cache: ChartCache) -> Value {
    match cache {
        ChartCache::Strings {
            declared_count,
            points,
        } => json!({
            "count": declared_count, "points": points.into_iter().map(|p| json!([p.idx, p.value])).collect::<Vec<_>>()
        }),
        ChartCache::Numbers {
            declared_count,
            format_code,
            points,
        } => json!({
            "count": declared_count, "format": format_code,
            "points": points.into_iter().map(|p| json!([p.idx, p.value.raw, p.value.value, p.value.format_code])).collect::<Vec<_>>()
        }),
    }
}

pub fn write(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let source_bytes = super::cases::read_fixture("poi/bar-chart.pptx");
    let mut package = Package::from_bytes(source_bytes.clone())?;
    let xml = String::from_utf8(package.read_part(PART)?)?;
    let needle = r#"<c:pt idx="1"><c:v>3.2</c:v></c:pt>"#;
    assert!(xml.contains(needle));
    let sparse = xml.replace(needle, "").replace(
        r#"<c:pt idx="2"><c:v>1.4</c:v></c:pt>"#,
        r#"<c:pt idx="2" formatCode="0.0"><c:v>+1.4E0</c:v></c:pt>"#,
    );
    package.set_part(PART, sparse.into_bytes())?;
    for (name, input) in [
        ("chart-cache", source_bytes),
        ("chart-cache-sparse", package.to_bytes()?),
    ] {
        let mut deck = Presentation::from_bytes(input)?;
        let baseline = deck.to_bytes()?;
        let mut chart = deck.bar_chart(0, 2)?;
        let group = chart.groups.remove(0);
        let series = group.series.into_iter().map(|s| {
            json!({"idx": s.idx, "order": s.order, "tx": source(s.name), "cat": source(s.categories), "val": source(s.values)})
        }).collect::<Vec<_>>();
        assert!(deck.to_bytes()? == baseline);
        std::fs::write(out.join(format!("{name}.pptx")), baseline)?;
        std::fs::write(
            out.join(format!("{name}.json")),
            serde_json::to_vec(&series)?,
        )?;
    }
    Ok(())
}
