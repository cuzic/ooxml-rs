use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ooxml_core::{EnumType, value::{DmlPercent, first_invalid_xml_char, is_xml_char}};
use ooxml_pptx::{BulletSize, BulletSpec, ColorSpec, ColorTransform, FontRef, SchemeColor, Spacing, TableColor, WriteColor};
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

#[cfg(test)]
impl<T: EnumType> schemars::JsonSchema for Token<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Token_{}", std::any::type_name::<T>().rsplit("::").next().unwrap()).into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "enum": T::VALUES })
    }
}

#[cfg(test)]
impl<const MIN: i64, const MAX: i64> schemars::JsonSchema for Number<MIN, MAX> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Number_{MIN}_{MAX}").replace('-', "m").into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "integer", "minimum": MIN, "maximum": MAX })
    }
}

/// JSON `true`: a flag whose only written value is on (`false` is `InvalidPlan`).
#[derive(Clone, Copy)]
pub struct True;

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        if bool::deserialize(d)? { Ok(Self) } else { Err(D::Error::custom("expected true")) }
    }
}

#[cfg(test)]
impl schemars::JsonSchema for True {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "True".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "boolean", "const": true })
    }
}

type Coordinate = Number<{-27_273_042_329_600}, 27_273_042_316_900>;
type Extent = Number<0, 27_273_042_316_900>;
type SlideSize = Number<914_400, 51_206_400>;
type Rotation = Number<{-2_147_483_648}, 2_147_483_647>;
type FixedAngle = Number<0, 21_599_999>;
type CropEdge = Number<{ i32::MIN as i64 }, { i32::MAX as i64 }>;

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub version: i64,
    // `parse` rejects a missing key, so the schema requires it (null is allowed).
    #[cfg_attr(test, schemars(required, schema_with = "nullable_base"))]
    pub base: Option<Base>,
    pub created: String,
    pub presentation: Settings,
    #[serde(default)]
    pub media: Vec<MediaEntry>,
    #[serde(default)]
    pub sections: Vec<NewSection>,
    #[serde(default)]
    pub layouts: Vec<Definition>,
    pub slides: Vec<Slide>,
}

// shortcut: provisional per-item limit, ADR-0037 §8 sets the final one.
pub const MAX_MEDIA: i64 = 16 * 1024 * 1024;

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind { Png, Jpeg, Gif, Svg }

impl MediaKind {
    /// Magic number of the declared kind (ADR-0037 §2).
    pub fn matches(self, bytes: &[u8]) -> bool {
        match self {
            Self::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Jpeg => bytes.starts_with(b"\xff\xd8\xff"),
            Self::Gif => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            // SVG has no magic number; ooxml-pptx refuses DTDs and external references at apply time.
            Self::Svg => std::str::from_utf8(bytes).is_ok(),
        }
    }
}

/// One media item: its declared kind and its length in the concatenated byte buffer.
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaEntry {
    pub kind: MediaKind,
    pub len: Number<0, MAX_MEDIA>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaRef {
    pub media: usize,
}

#[cfg(test)]
fn nullable_base(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "anyOf": [g.subschema_for::<Base>(), { "type": "null" }] })
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Base {
    pub sha256: String,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Settings {
    pub slide_size: Option<Size>,
    pub rtl: Option<bool>,
    #[serde(default)]
    pub props: Props,
    pub theme_fonts: Option<ThemeFonts>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeFonts {
    pub major: Option<String>,
    pub minor: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub cx: SlideSize,
    pub cy: SlideSize,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Props {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub company: Option<String>,
    pub revision: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSection {
    pub title: String,
}

fn number_override<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<SlideNumber>>, D::Error> {
    Option::deserialize(d).map(Some)
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Slide {
    pub layout: Layout,
    pub hidden: bool,
    pub background: Option<Background>,
    // Missing inherits the layout, explicit null clears it.
    #[serde(default, deserialize_with = "number_override")]
    #[cfg_attr(test, schemars(with = "Option<SlideNumber>"))]
    pub slide_number: Option<Option<SlideNumber>>,
    pub notes: Option<String>,
    pub section: Option<SlideSection>,
    pub objects: Vec<Object>,
}

/// A slide object captured before its `kind` is known. Decoding stays in two
/// steps so every object error keeps the absolute plan path: top-level
/// duplicate keys are refused while buffering (as derived decoding would),
/// then [`Object::typed`] decodes the buffered raw JSON against the schema
/// for the object's `kind`, so nested duplicate keys are refused with the
/// enclosing path instead of collapsing last-wins in a `Value`.
pub struct Object {
    raw: String,
    kind: Value,
    typed: Option<TypedObject>,
}

#[cfg(test)]
impl schemars::JsonSchema for Object {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Object".into()
    }

    // Decoding is by `kind`: a shape or picture is a `Shape`, a table is a `Table`.
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "anyOf": [g.subschema_for::<Shape>(), g.subschema_for::<Table>()] })
    }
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
                Ok(Object { raw, kind, typed: None })
            }
        }
        d.deserialize_map(ObjectVisitor)
    }
}

/// A slide object decoded against its own schema.
pub enum TypedObject {
    Shape(Box<Shape>),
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
    /// Decode once against the schema for `kind` and keep the result.
    pub fn typed_mut(&mut self, path: &str) -> Result<&mut TypedObject> {
        if self.typed.is_none() {
            self.typed = Some(match self.kind.as_str() {
                Some("shape" | "picture") => decode_raw(&self.raw, path).map(|s| TypedObject::Shape(Box::new(s)))?,
                Some("table") => decode_raw(&self.raw, path).map(TypedObject::Table)?,
                _ => return Err(invalid(&format!("{path}/kind"), "expected shape, picture or table")),
            });
        }
        Ok(self.typed.as_mut().expect("decoded above"))
    }

    /// The object after validation decoded it.
    pub fn decoded(&self) -> &TypedObject {
        self.typed.as_ref().expect("validated object")
    }
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Background {
    Solid(Color),
    Image(MediaRef),
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideNumber {
    pub rect: BoxRect,
    pub align: Token<dml::TextAlignmentTypeValues>,
    #[serde(default)]
    pub body: SlideNumberBody,
    #[serde(default)]
    pub run: SlideNumberRun,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideNumberBody {
    pub anchor: Option<Token<dml::TextAnchoringTypeValues>>,
    pub insets: Option<[Number<0, 2_147_483_647>; 4]>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideNumberRun {
    pub sz: Option<Number<100, 400_000>>,
    pub b: Option<bool>,
    pub color: Option<Color>,
    pub font: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideSection {
    #[serde(rename = "new")]
    pub new_index: Option<usize>,
    pub existing: Option<usize>,
    pub name: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Layout {
    #[serde(rename = "existing")]
    Existing(Existing),
    #[serde(rename = "defined")]
    Defined(usize),
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Definition {
    pub name: String,
    pub background: Option<Background>,
    pub slide_number: Option<SlideNumber>,
    pub objects: Vec<Shape>,
    pub placeholders: Vec<Slot>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub name: String,
    pub kind: String,
    pub rect: BoxRect,
    pub prompt: Option<String>,
    /// The formatted prompt paragraphs (PptxGenJS placeholder style options);
    /// empty keeps `prompt` as plain text.
    #[serde(default)]
    pub paragraphs: Vec<Paragraph>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Existing {
    pub master: usize,
    pub layout: usize,
    pub name: String,
    pub part: String,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Shape {
    pub kind: String,
    pub name: Option<String>,
    pub rect: Option<BoxRect>,
    pub rot: Option<Rotation>,
    pub flip_h: Option<bool>,
    pub flip_v: Option<bool>,
    pub geometry: Option<Geometry>,
    pub text_box: Option<bool>,
    pub placeholder: Option<Placeholder>,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    pub link: Option<Link>,
    pub shadow: Option<Shadow>,
    pub media: Option<usize>,
    /// Picture only: media index of the SVG source; `media` is then its PNG fallback.
    pub svg: Option<usize>,
    /// Picture only: `a:srcRect` in thousandths of a percent (ADR-0037 M1 unit 12).
    pub crop: Option<Crop>,
    /// Picture only: clip to an ellipse (PptxGenJS `rounding`).
    pub rounding: Option<bool>,
    /// Picture only: `a:blip/a:alphaModFix@amt`, opacity in thousandths of a percent
    /// (PptxGenJS `transparency`, ADR-0037 M1 additional unit C).
    pub alpha: Option<Number<0, 100_000>>,
    pub alt_text: Option<String>,
    #[serde(default)]
    pub body: Body,
    #[serde(default)]
    pub paragraphs: Vec<Paragraph>,
}

/// Signed crop edges in thousandths of a percent. Opposite edges must total less than 100000 (checked in `validate_picture`).
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub l: CropEdge,
    pub t: CropEdge,
    pub r: CropEdge,
    pub b: CropEdge,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxRect {
    pub x: Coordinate,
    pub y: Coordinate,
    pub cx: Extent,
    pub cy: Extent,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub preset: Token<dml::ShapeTypeValues>,
    pub adj: Option<Vec<(String, i64)>>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placeholder {
    pub name: Option<String>,
    pub r#type: Option<Token<pml::PlaceholderValues>>,
    pub idx: Option<u32>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Fill {
    None(bool),
    Solid(Color),
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    /// With `solid`, or neither: `{}` is an empty `a:ln` (PptxGenJS v4.0.1
    /// src/gen-objects.ts:671,1062 and src/gen-xml.ts:507-515).
    pub w: Option<Number<0, 20_116_800>>,
    pub solid: Option<Color>,
    pub dash: Option<Token<dml::PresetLineDashValues>>,
    pub head: Option<Token<dml::LineEndValues>>,
    pub tail: Option<Token<dml::LineEndValues>>,
}

impl Line {
    pub fn check(&self, path: &str) -> Result<()> {
        match (&self.w, &self.solid) {
            (Some(_), Some(c)) => c.spec(&format!("{path}/solid")).map(drop),
            (None, None) if self.dash.is_none() && self.head.is_none() && self.tail.is_none() => Ok(()),
            (None, None) => Err(invalid(path, "an empty line has no dash or ends")),
            _ => Err(invalid(path, "expected both w and solid, or neither")),
        }
    }
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shadow {
    Outer(ShadowBody),
    Inner(ShadowBody),
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowBody {
    pub blur: Extent,
    pub distance: Extent,
    pub direction: FixedAngle,
    pub color: ShadowColor,
    pub alpha: Number<0, 100_000>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowColor {
    pub rgb: String,
}

impl ShadowColor {
    pub fn spec(&self, path: &str) -> Result<ColorSpec> {
        Ok(ColorSpec { color: hex_color(&format!("{path}/rgb"), &self.rgb)?, transforms: vec![] })
    }
}

fn hex_color(path: &str, s: &str) -> Result<WriteColor> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(path, "expected six hex digits"));
    }
    let [_, r, g, b] = u32::from_str_radix(s, 16).unwrap().to_be_bytes();
    Ok(WriteColor::Rgb([r, g, b]))
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub url: Option<String>,
    pub slide: Option<i64>,
    pub tooltip: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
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
            (Some(s), None) => hex_color(&format!("{path}/rgb"), s)?,
            (None, Some(s)) => WriteColor::Scheme(s.0),
            _ => return Err(invalid(path, "expected exactly one of rgb and scheme")),
        };
        let transforms = self.alpha.into_iter().map(|a| ColorTransform::Alpha(a.0 as i32)).collect();
        Ok(ColorSpec { color, transforms })
    }
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub anchor: Option<Token<dml::TextAnchoringTypeValues>>,
    pub insets: Option<[Number<0, 2_147_483_647>; 4]>,
    pub wrap: Option<Wrap>,
    pub autofit: Option<Fit>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Wrap { Square, None }

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Fit { None, Normal, Shape }

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Paragraph {
    pub align: Option<Token<dml::TextAlignmentTypeValues>>,
    pub level: Option<Number<0, 8>>,
    pub bullet: Option<Bullet>,
    pub space_before: Option<ParaSpacing>,
    pub space_after: Option<ParaSpacing>,
    pub line_spacing: Option<ParaSpacing>,
    pub tab_stops: Option<Vec<TabStopValue>>,
    pub mar_l: Option<Number<0, 51_206_400>>,
    pub indent: Option<Number<{-51_206_400}, 51_206_400>>,
    pub end_para: Option<EndPara>,
    pub runs: Vec<Run>,
}

/// `a:endParaRPr`: the paragraph mark's language, size and face (the face
/// goes to latin, ea and cs). PptxGenJS 4.0.1 src/gen-xml.ts:1308-1326.
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndPara {
    pub lang: String,
    pub sz: Option<Number<100, 400_000>>,
    pub font: Option<String>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub enum Bullet {
    None(bool),
    Char(CharBullet),
    AutoNum(AutoNum),
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CharBullet {
    pub char: String,
    pub size_pct: Option<Number<25_000, 400_000>>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AutoNum {
    pub scheme: Token<dml::TextAutoNumberSchemeValues>,
    pub start_at: Number<1, 32_767>,
    /// `a:buSzPct` of the numbers (ADR-0037 M1 additional unit C).
    pub size_pct: Option<Number<25_000, 400_000>>,
    /// `a:buFont@typeface` of the numbers, e.g. `+mj-lt`.
    pub font: Option<String>,
}

impl Bullet {
    pub fn spec(&self, path: &str) -> Result<BulletSpec> {
        match self {
            Self::None(true) => Ok(BulletSpec::None),
            Self::None(false) => Err(invalid(&format!("{path}/none"), "expected true")),
            Self::Char(b) => {
                let mut chars = b.char.chars();
                let single = match (chars.next(), chars.next()) {
                    (Some(char), None) => char,
                    _ => return Err(invalid(&format!("{path}/char/char"), "expected one character")),
                };
                if !is_xml_char(single) {
                    return Err(error("InvalidXmlChar", &format!("{path}/char/char"), "character forbidden in XML 1.0"));
                }
                Ok(BulletSpec::Char {
                    char: single,
                    font: None,
                    size: b.size_pct.map(|v| BulletSize::Percent(DmlPercent::Thousandths(v.0 as i32))),
                    color: None,
                })
            }
            Self::AutoNum(b) => {
                if b.font.as_deref() == Some("") {
                    return Err(invalid(&format!("{path}/autoNum/font"), "expected a typeface"));
                }
                Ok(BulletSpec::AutoNumber {
                    scheme: b.scheme.0,
                    start_at: b.start_at.0 as i32,
                    font: b.font.clone().map(FontRef::Typeface),
                    size: b.size_pct.map(|v| BulletSize::Percent(DmlPercent::Thousandths(v.0 as i32))),
                })
            }
        }
    }
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParaSpacing {
    pub points: Option<Number<0, 158_400>>,
    pub percent: Option<Number<0, 13_200_000>>,
}

impl ParaSpacing {
    pub fn spacing(&self, path: &str) -> Result<Spacing> {
        match (self.points, self.percent) {
            (Some(p), None) => Ok(Spacing::Points(p.0)),
            (None, Some(p)) => Ok(Spacing::Percent(DmlPercent::Thousandths(p.0 as i32))),
            _ => Err(invalid(path, "expected exactly one of points and percent")),
        }
    }
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabStopValue {
    pub pos: Number<{-2_147_483_648}, 2_147_483_647>,
    pub algn: Token<dml::TextTabAlignmentValues>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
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
    pub link: Option<Link>,
    pub strike: Option<Token<dml::TextStrikeValues>>,
    /// Thousandths of a percent of the font size (`a:rPr@baseline`).
    pub baseline: Option<Number<{-400_000}, 400_000>>,
    /// Hundredths of a point (`a:rPr@spc`).
    pub spc: Option<Number<{-400_000}, 400_000>>,
    pub kern: Option<Number<0, 400_000>>,
    pub highlight: Option<Color>,
    #[serde(rename = "uFill")]
    pub u_fill: Option<Color>,
    /// An `a:br` before the run. An empty unlinked run with a break writes only the break.
    #[serde(rename = "breakBefore")]
    pub break_before: Option<True>,
}

/// Rows contain only span origins. Covered positions are implicit.
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Table {
    pub kind: String,
    pub rect: BoxRect,
    pub grid: Vec<Number<0, 2_147_483_647>>,
    pub row_heights: Vec<Number<0, 2_147_483_647>>,
    pub rows: Vec<TableRow>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCell {
    pub paragraphs: Vec<Paragraph>,
    /// Left, top, right, bottom, as `Body.insets`.
    pub margins: [Number<0, 2_147_483_647>; 4],
    pub borders: CellBorders,
    pub colspan: Option<Number<1, 1000>>,
    pub rowspan: Option<Number<1, 1000>>,
    pub anchor: Option<Token<dml::TextAnchoringTypeValues>>,
    pub fill: Option<Color>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellBorders {
    pub left: Option<BorderLine>,
    pub top: Option<BorderLine>,
    pub right: Option<BorderLine>,
    pub bottom: Option<BorderLine>,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub enum BorderDash {
    #[serde(rename = "sysDash")]
    SysDash,
}

#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BorderLine {
    pub dash: Option<BorderDash>,
    pub w: Number<0, 20_116_800>,
    pub solid: Color,
}

impl BorderLine {
    /// The `ooxml-pptx` border line. Table borders carry no alpha (upstream
    /// writes none), so an alpha is refused rather than dropped.
    pub fn line(&self, path: &str) -> Result<ooxml_pptx::Line> {
        let solid = format!("{path}/solid");
        let color = self.solid.table_color(&solid)?;
        let width = self.w.0;
        Ok(match self.dash {
            Some(BorderDash::SysDash) => ooxml_pptx::Line::SysDash { width, color },
            None => ooxml_pptx::Line::Solid { width, color },
        })
    }
}

impl Color {
    pub fn table_color(&self, solid: &str) -> Result<TableColor> {
        if self.alpha.is_some() {
            return Err(invalid(solid, "alpha is unsupported in table colors"));
        }
        let color = match (&self.rgb, self.scheme) {
            (Some(s), None) => {
                if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid(&format!("{solid}/rgb"), "expected six hex digits"));
                }
                let [_, r, g, b] = u32::from_str_radix(s, 16).unwrap().to_be_bytes();
                TableColor::Rgb([r, g, b])
            }
            (None, Some(s)) => TableColor::Scheme(s.0.as_str().into()),
            _ => return Err(invalid(solid, "expected exactly one of rgb and scheme")),
        };
        Ok(color)
    }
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
            let mut parts = path.rsplit('/');
            let last = parts.next();
            // Geometry adjustments are pairs: [["adj", 16667]].
            let pair = parts.next() == Some("adj") && last.is_some_and(|s| !s.is_empty());
            if !(pair || matches!(last, Some("slides" | "layouts" | "placeholders" | "sections" | "objects" | "media" | "paragraphs" | "runs" | "insets" | "adj" | "tabStops"
                | "rows" | "cells" | "grid" | "rowHeights" | "margins"))) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `OOXML_UPDATE_SCHEMA=1 cargo test -p ooxml-pptx-wasm schema` rewrites the file.
    #[test]
    fn schema_file_matches_the_types() {
        let schema = schemars::schema_for!(Plan);
        let fresh = serde_json::to_string_pretty(&schema).unwrap() + "\n";
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/plan.schema.json");
        if std::env::var_os("OOXML_UPDATE_SCHEMA").is_some() {
            std::fs::write(path, &fresh).unwrap();
        }
        let committed = std::fs::read_to_string(path).expect("plan.schema.json is committed");
        // Compare as JSON values: workspace feature unification can turn on serde_json's
        // preserve_order, which changes key order but not the schema.
        let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert!(parse(&committed) == parse(&fresh), "plan.schema.json is stale: run with OOXML_UPDATE_SCHEMA=1");
    }

    #[test]
    fn bullet_spec_char() {
        let bullet = Bullet::Char(CharBullet { char: "•".into(), size_pct: Some(Number(100_000)) });
        std::assert_matches!(bullet.spec("/b"), Ok(BulletSpec::Char { .. }));
        let err = Bullet::Char(CharBullet { char: "ab".into(), size_pct: None }).spec("/b").unwrap_err();
        assert_eq!((err.code, err.path.as_str()), ("InvalidPlan", "/b/char/char"));
        let err = Bullet::Char(CharBullet { char: "\0".into(), size_pct: None }).spec("/b").unwrap_err();
        assert_eq!((err.code, err.path.as_str()), ("InvalidXmlChar", "/b/char/char"));
        let err = Bullet::None(false).spec("/b").unwrap_err();
        assert_eq!((err.code, err.path.as_str()), ("InvalidPlan", "/b/none"));
    }
}
