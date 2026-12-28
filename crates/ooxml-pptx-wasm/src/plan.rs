use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ooxml_core::{EnumType, value::first_invalid_xml_char};
use ooxml_pptx::{ColorSpec, ColorTransform, SchemeColor, TableColor, WriteColor};
use ooxml_schema::{dml, pml};
use serde::{Deserialize, Deserializer, Serialize, de::{Error, MapAccess, Visitor}};
use serde_json::{Value, value::RawValue};
use serde_path_to_error::Segment;

#[derive(Debug, Serialize)]
pub struct BuildError {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, BuildError>;

pub fn error(code: &'static str, path: &str, message: impl Into<String>) -> BuildError {
    BuildError { code, path: path.into(), message: message.into() }
}

pub fn invalid(path: &str, message: &str) -> BuildError {
    error("InvalidPlan", path, message)
}

#[derive(Clone, Copy)]
pub struct Token<T>(pub T);

impl<'de, T: EnumType> Deserialize<'de> for Token<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        T::parse(&s).map(Self).ok_or_else(|| D::Error::custom("unknown OOXML value"))
    }
}

#[derive(Clone, Copy)]
pub struct Number<const MIN: i64, const MAX: i64>(pub i64);

impl<'de, const MIN: i64, const MAX: i64> Deserialize<'de> for Number<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let n = i64::deserialize(d)?;
        if !(MIN..=MAX).contains(&n) {
            return Err(D::Error::custom(format!("out of range: expected {MIN}..={MAX}")));
        }
        Ok(Self(n))
    }
}

type Coordinate = Number<{-27_273_042_329_600}, 27_273_042_316_900>;
type Extent = Number<0, 27_273_042_316_900>;
type SlideSize = Number<914_400, 51_206_400>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub version: i64,
    pub base: Option<Base>,
    pub created: String,
    pub presentation: Settings,
    pub slides: Vec<Slide>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Base {
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Settings {
    pub slide_size: Option<Size>,
    #[serde(default)]
    pub props: Props,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub cx: SlideSize,
    pub cy: SlideSize,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Props {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub company: Option<String>,
    pub revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub layout: Layout,
    pub hidden: bool,
    pub notes: Option<String>,
    pub objects: Vec<Object>,
}

/// A slide object captured before its `kind` is known. Decoding stays in two
/// steps so every object error keeps the absolute plan path: top-level
/// duplicate keys are refused while buffering (as derived decoding would),
/// then [`Object::typed`] decodes the buffered raw JSON against the schema
/// for the object's `kind`, so nested duplicate keys are refused with the
/// enclosing path instead of collapsing last-wins in a `Value`.
#[derive(Debug)]
pub struct Object {
    raw: String,
    kind: Value,
}

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = Object;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a slide object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Object, A::Error> {
                let mut raw = String::from("{");
                let mut seen = std::collections::HashSet::new();
                let mut kind = Value::Null;
                let mut first = true;
                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(A::Error::custom(format!("duplicate field `{key}`")));
                    }
                    let value: Box<RawValue> = map.next_value()?;
                    if !first {
                        raw.push(',');
                    }
                    first = false;
                    raw.push_str(&serde_json::to_string(&key).map_err(A::Error::custom)?);
                    raw.push(':');
                    raw.push_str(value.get());
                    if key == "kind" {
                        kind = serde_json::from_str(value.get()).map_err(A::Error::custom)?;
                    }
                }
                raw.push('}');
                Ok(Object { raw, kind })
            }
        }
        d.deserialize_map(ObjectVisitor)
    }
}

/// A slide object decoded against its own schema.
pub enum TypedObject {
    Shape(Shape),
    Table(Table),
}

fn decode_raw<T: serde::de::DeserializeOwned>(raw: &str, path: &str) -> Result<T> {
    let mut de = serde_json::Deserializer::from_str(raw);
    serde_path_to_error::deserialize(&mut de).map_err(|e| decode_error(path, &e))
}

fn decode_error<E: std::fmt::Display>(path: &str, e: &serde_path_to_error::Error<E>) -> BuildError {
    let mut rel = String::new();
    for segment in e.path() {
        match segment {
            Segment::Seq { index } => rel.push_str(&format!("/{index}")),
            Segment::Map { key } => rel = pointer(&rel, key),
            Segment::Enum { variant } => rel = pointer(&rel, variant),
            Segment::Unknown => {}
        }
    }
    let msg = e.inner().to_string();
    let code = if msg.starts_with("out of range:") { "ValueOutOfRange" } else { "InvalidPlan" };
    error(code, &format!("{path}{rel}"), msg)
}

impl Object {
    pub fn typed(&self, path: &str) -> Result<TypedObject> {
        match self.kind.as_str() {
            Some("shape") => decode_raw(&self.raw, path).map(TypedObject::Shape),
            Some("table") => decode_raw(&self.raw, path).map(TypedObject::Table),
            _ => Err(invalid(&format!("{path}/kind"), "expected shape or table")),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub existing: Existing,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Existing {
    pub master: usize,
    pub layout: usize,
    pub name: String,
    pub part: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Shape {
    pub kind: String,
    pub name: Option<String>,
    pub rect: Option<BoxRect>,
    pub geometry: Option<Geometry>,
    pub text_box: Option<bool>,
    pub placeholder: Option<Placeholder>,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    #[serde(default)]
    pub body: Body,
    pub paragraphs: Vec<Paragraph>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxRect {
    pub x: Coordinate,
    pub y: Coordinate,
    pub cx: Extent,
    pub cy: Extent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub preset: Token<dml::ShapeTypeValues>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placeholder {
    pub r#type: Option<Token<pml::PlaceholderValues>>,
    pub idx: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Fill {
    None(bool),
    Solid(Color),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub w: Number<0, 20_116_800>,
    pub solid: Color,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Color {
    pub rgb: Option<String>,
    pub scheme: Option<Token<SchemeColor>>,
    pub alpha: Option<Number<0, 100_000>>,
}

impl Color {
    pub fn spec(&self, path: &str) -> Result<ColorSpec> {
        let color = match (&self.rgb, self.scheme) {
            (Some(s), None) => {
                if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid(&format!("{path}/rgb"), "expected six hex digits"));
                }
                let [_, r, g, b] = u32::from_str_radix(s, 16).unwrap().to_be_bytes();
                WriteColor::Rgb([r, g, b])
            }
            (None, Some(s)) => WriteColor::Scheme(s.0),
            _ => return Err(invalid(path, "expected exactly one of rgb and scheme")),
        };
        let transforms = self.alpha.into_iter().map(|a| ColorTransform::Alpha(a.0 as i32)).collect();
        Ok(ColorSpec { color, transforms })
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub anchor: Option<Token<dml::TextAnchoringTypeValues>>,
    pub insets: Option<[Number<0, 2_147_483_647>; 4]>,
    pub wrap: Option<Wrap>,
    pub autofit: Option<Fit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Wrap { Square, None }

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Fit { None, Normal, Shape }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paragraph {
    pub align: Option<Token<dml::TextAlignmentTypeValues>>,
    pub level: Option<Number<0, 8>>,
    pub runs: Vec<Run>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub text: String,
    pub sz: Option<Number<100, 400_000>>,
    pub b: Option<bool>,
    pub i: Option<bool>,
    pub u: Option<Token<dml::TextUnderlineValues>>,
    pub color: Option<Color>,
    pub font: Option<String>,
}

/// A table object. The shape is the M2 one restricted to one row: M2 widens
/// validation (several rows, spans, fills) without changing this format.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Table {
    pub kind: String,
    pub rect: BoxRect,
    pub grid: Vec<Number<0, 2_147_483_647>>,
    pub row_heights: Vec<Number<0, 2_147_483_647>>,
    pub rows: Vec<TableRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCell {
    pub paragraphs: Vec<Paragraph>,
    /// Left, top, right, bottom, as `Body.insets`.
    pub margins: [Number<0, 2_147_483_647>; 4],
    pub borders: CellBorders,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellBorders {
    pub left: Option<BorderLine>,
    pub top: Option<BorderLine>,
    pub right: Option<BorderLine>,
    pub bottom: Option<BorderLine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BorderLine {
    pub w: Number<0, 20_116_800>,
    pub solid: Color,
}

impl BorderLine {
    /// The `ooxml-pptx` border line. Table borders carry no alpha (upstream
    /// writes none), so an alpha is refused rather than dropped.
    pub fn line(&self, path: &str) -> Result<ooxml_pptx::Line> {
        let solid = format!("{path}/solid");
        if self.solid.alpha.is_some() {
            return Err(invalid(&solid, "alpha is unsupported in table borders"));
        }
        let color = match (&self.solid.rgb, self.solid.scheme) {
            (Some(s), None) => {
                if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid(&format!("{solid}/rgb"), "expected six hex digits"));
                }
                let [_, r, g, b] = u32::from_str_radix(s, 16).unwrap().to_be_bytes();
                TableColor::Rgb([r, g, b])
            }
            (None, Some(s)) => TableColor::Scheme(s.0.as_str().into()),
            _ => return Err(invalid(&solid, "expected exactly one of rgb and scheme")),
        };
        Ok(ooxml_pptx::Line::Solid { width: self.w.0, color })
    }
}

/// Paragraph and run checks shared by shapes and table cells.
pub fn validate_paragraphs(paragraphs: &[Paragraph], path: &str) -> Result<()> {
    for (i, para) in paragraphs.iter().enumerate() {
        for (j, run) in para.runs.iter().enumerate() {
            if run.text.contains(['\r', '\n']) {
                return Err(invalid(&format!("{path}/paragraphs/{i}/runs/{j}/text"), "line break in run"));
            }
            if let Some(c) = &run.color {
                c.spec(&format!("{path}/paragraphs/{i}/runs/{j}/color"))?;
            }
        }
    }
    Ok(())
}

fn pointer(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

// Derived struct deserializers also accept positional arrays. Only the
// named arrays in the wire format may be encoded as sequences.
fn check_json(value: &serde_json::Value, path: &str) -> Result<()> {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            if path.ends_with("/wrap") || path.ends_with("/autofit") {
                return Err(invalid(path, "expected a string"));
            }
            for (key, child) in map {
                check_json(child, &pointer(path, key))?;
            }
        }
        Value::Array(items) => {
            if !matches!(path.rsplit('/').next(), Some("slides" | "objects" | "paragraphs" | "runs" | "insets"
                | "rows" | "cells" | "grid" | "rowHeights" | "margins")) {
                return Err(invalid(path, "unexpected array"));
            }
            for (i, child) in items.iter().enumerate() {
                check_json(child, &format!("{path}/{i}"))?;
            }
        }
        Value::String(s) if first_invalid_xml_char(s).is_some() =>
            return Err(error("InvalidXmlChar", path, "character forbidden in XML 1.0")),
        _ => {}
    }
    Ok(())
}

pub fn parse(text: &str) -> Result<Plan> {
    // shortcut: provisional limit, ADR-0037 §8 sets it from spike S1b
    if text.len() > 16 * 1024 * 1024 {
        return Err(error("PlanTooLarge", "", "plan exceeds 16 MiB"));
    }
    // Check strings before enum decoding, including invalid XML inside a
    // token. Let the typed decoder report paths for malformed input.
    let json = serde_json::from_str(text);
    if let Ok(value) = &json {
        check_json(value, "")?;
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let plan: Plan = serde_path_to_error::deserialize(&mut de).map_err(|e| decode_error("", &e))?;
    let json = json.map_err(|e| invalid("", &e.to_string()))?;
    if json.get("base").is_none() {
        return Err(invalid("/base", "missing base"));
    }
    if plan.version != 1 {
        return Err(error("UnsupportedVersion", "/version", "expected plan version 1"));
    }
    if let Some(base) = &plan.base
        && (base.sha256.len() != 64 || !base.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
        return Err(invalid("/base/sha256", "expected 64 lowercase hex digits"));
    }
    Ok(plan)
}

pub fn timestamp(s: &str) -> Option<SystemTime> {
    if s.len() != 20 || !s.bytes().zip(b"0000-00-00T00:00:00Z").all(|(b, &c)|
        if c == b'0' { b.is_ascii_digit() } else { b == c }) {
        return None;
    }
    let year: u64 = s[..4].parse().ok()?;
    let month: usize = s[5..7].parse().ok()?;
    let day: u64 = s[8..10].parse().ok()?;
    let hour: u64 = s[11..13].parse().ok()?;
    let min: u64 = s[14..16].parse().ok()?;
    let sec: u64 = s[17..19].parse().ok()?;
    let leaps = |y: u64| y / 4 - y / 100 + y / 400;
    let feb = 28 + leaps(year) - leaps(year.saturating_sub(1));
    let lengths = [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if year < 1970 || !(1..=12).contains(&month) || !(1..=lengths[month - 1]).contains(&day)
        || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let days = (year - 1970) * 365 + leaps(year - 1) - leaps(1969)
        + lengths[..month - 1].iter().sum::<u64>() + day - 1;
    UNIX_EPOCH.checked_add(Duration::from_secs(days * 86400 + hour * 3600 + min * 60 + sec))
}
