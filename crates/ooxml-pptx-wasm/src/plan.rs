use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ooxml_core::{EnumType, value::first_invalid_xml_char};
use ooxml_pptx::{ColorSpec, ColorTransform, SchemeColor, WriteColor};
use ooxml_schema::{dml, pml};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_path_to_error::Segment;

#[derive(Debug, Serialize)]
pub struct BuildError {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, BuildError>;

/// The only plan version `parse` accepts. The JSON Schema pins the same value.
pub const PLAN_VERSION: i64 = 1;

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

pub type Coordinate = Number<{-27_273_042_329_600}, 27_273_042_316_900>;
pub type Extent = Number<0, 27_273_042_316_900>;
pub type SlideSize = Number<914_400, 51_206_400>;
/// Alpha in thousandths of a percent.
pub type Alpha = Number<0, 100_000>;
/// Line width in EMU.
pub type LineWidth = Number<0, 20_116_800>;
/// One body inset in EMU.
pub type Inset = Number<0, 2_147_483_647>;
/// Paragraph outline level.
pub type OutlineLevel = Number<0, 8>;
/// Font size in hundredths of a point.
pub type FontSize = Number<100, 400_000>;

/// Plan version: a plain integer on the wire; the schema pins `PLAN_VERSION`.
#[derive(Deserialize)]
pub struct Version(pub i64);

/// Creation timestamp: a plain string on the wire; `parse` checks the shape.
#[derive(Deserialize)]
pub struct Created(pub String);

/// Base fingerprint: a plain string on the wire; `parse` checks the hex shape.
#[derive(Deserialize)]
pub struct Sha256(pub String);

/// Six hex digits: a plain string on the wire; `Color::spec` checks the shape.
#[derive(Deserialize)]
pub struct Rgb(pub String);

/// One plan object: the serde struct and its JSON Schema from one field list.
///
/// Each field is `req` (required), `opt` (may be missing or null), `def`
/// (`#[serde(default)]`, may be missing but not null) or `reqnull` (must be
/// present but may be null). An optional `=> "wire"` overrides the wire name;
/// otherwise the Rust field name is used. Every struct denies unknown fields,
/// so the schema sets `additionalProperties: false`.
///
/// A macro call cannot expand to struct fields, so the fields are munched one
/// at a time into token lists and emitted literally at the end.
macro_rules! plan_struct {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident { $($body:tt)* }
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$(#[$meta])* $vis struct $name]
            [] [] []
            [$($body)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [req $field:ident : $fty:ty => $wire:literal, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* #[serde(rename = $wire)] pub $field: $fty,]
            [$($schema)* ($wire, <$fty as $crate::schema::Schema>::schema()),]
            [$($required)* Some($wire),]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [req $field:ident : $fty:ty, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* pub $field: $fty,]
            [$($schema)* (stringify!($field), <$fty as $crate::schema::Schema>::schema()),]
            [$($required)* Some(stringify!($field)),]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [def $field:ident : $fty:ty => $wire:literal, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* #[serde(default, rename = $wire)] pub $field: $fty,]
            [$($schema)* ($wire, <$fty as $crate::schema::Schema>::schema()),]
            [$($required)* None::<&str>,]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [def $field:ident : $fty:ty, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* #[serde(default)] pub $field: $fty,]
            [$($schema)* (stringify!($field), <$fty as $crate::schema::Schema>::schema()),]
            [$($required)* None::<&str>,]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [opt $field:ident : $fty:ty => $wire:literal, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* #[serde(rename = $wire)] pub $field: Option<$fty>,]
            [$($schema)* (
                $wire,
                $crate::schema::opt(<$fty as $crate::schema::Schema>::schema())
            ),]
            [$($required)* None::<&str>,]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [opt $field:ident : $fty:ty, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* pub $field: Option<$fty>,]
            [$($schema)* (
                stringify!($field),
                $crate::schema::opt(<$fty as $crate::schema::Schema>::schema())
            ),]
            [$($required)* None::<&str>,]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [reqnull $field:ident : $fty:ty => $wire:literal, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* #[serde(rename = $wire)] pub $field: Option<$fty>,]
            [$($schema)* (
                $wire,
                $crate::schema::opt(<$fty as $crate::schema::Schema>::schema())
            ),]
            [$($required)* Some($wire),]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        [reqnull $field:ident : $fty:ty, $($rest:tt)*]
    ) => {
        plan_struct! {
            @parse
            [$name]
            [$($head)*]
            [$($fields)* pub $field: Option<$fty>,]
            [$($schema)* (
                stringify!($field),
                $crate::schema::opt(<$fty as $crate::schema::Schema>::schema())
            ),]
            [$($required)* Some(stringify!($field)),]
            [$($rest)*]
        }
    };
    (
        @parse
        [$name:ident]
        [$($head:tt)*]
        [$($fields:tt)*]
        [$($schema:tt)*]
        [$($required:tt)*]
        []
    ) => {
        #[derive(::serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        $($head)* {
            $($fields)*
        }

        impl $crate::schema::Schema for $name {
            fn schema() -> ::serde_json::Value {
                let required: Vec<&str> = [$($required)*].into_iter().flatten().collect();
                $crate::schema::object(vec![$($schema)*], &required)
            }
        }
    };
}

/// One plan string enum: the serde enum and its JSON Schema from one list.
macro_rules! plan_string_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($variant:ident => $wire:literal),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(::serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        $vis enum $name {
            $(#[serde(rename = $wire)] $variant),*
        }

        impl $crate::schema::Schema for $name {
            fn schema() -> ::serde_json::Value {
                ::serde_json::json!({"type": "string", "enum": [$($wire),*]})
            }
        }
    };
}

/// One plan tagged enum: the serde enum and its JSON Schema from one list.
/// Each variant is an object with exactly one key on the wire.
macro_rules! plan_tagged_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($variant:ident($fty:ty) => $wire:literal),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(::serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        $vis enum $name {
            $(#[serde(rename = $wire)] $variant($fty)),*
        }

        impl $crate::schema::Schema for $name {
            fn schema() -> ::serde_json::Value {
                ::serde_json::json!({
                    "anyOf": [
                        $($crate::schema::variant(
                            $wire,
                            <$fty as $crate::schema::Schema>::schema()
                        )),*
                    ]
                })
            }
        }
    };
}

plan_struct! {
    pub struct Plan {
        req version: Version,
        // `parse` rejects a missing key; serde alone would accept it.
        reqnull base: Base,
        req created: Created,
        req presentation: Settings,
        req slides: Vec<Slide>,
    }
}

plan_struct! {
    pub struct Base {
        req sha256: Sha256,
    }
}

plan_struct! {
    pub struct Settings {
        opt slide_size: Size => "slideSize",
        def props: Props,
    }
}

plan_struct! {
    pub struct Size {
        req cx: SlideSize,
        req cy: SlideSize,
    }
}

plan_struct! {
    #[derive(Default)]
    pub struct Props {
        opt title: String,
        opt subject: String,
        opt author: String,
        opt company: String,
        opt revision: String,
    }
}

plan_struct! {
    pub struct Slide {
        req layout: Layout,
        req hidden: bool,
        opt notes: String,
        req objects: Vec<Shape>,
    }
}

plan_struct! {
    pub struct Layout {
        req existing: Existing,
    }
}

plan_struct! {
    pub struct Existing {
        req master: usize,
        req layout: usize,
        req name: String,
        req part: String,
    }
}

plan_struct! {
    pub struct Shape {
        req kind: String,
        opt name: String,
        opt rect: BoxRect,
        opt geometry: Geometry,
        opt text_box: bool => "textBox",
        opt placeholder: Placeholder,
        opt fill: Fill,
        opt line: Line,
        def body: Body,
        req paragraphs: Vec<Paragraph>,
    }
}

plan_struct! {
    pub struct BoxRect {
        req x: Coordinate,
        req y: Coordinate,
        req cx: Extent,
        req cy: Extent,
    }
}

plan_struct! {
    pub struct Geometry {
        req preset: Token<dml::ShapeTypeValues>,
    }
}

plan_struct! {
    pub struct Placeholder {
        opt r#type: Token<pml::PlaceholderValues> => "type",
        opt idx: u32,
    }
}

plan_tagged_enum! {
    pub enum Fill {
        None(bool) => "none",
        Solid(Color) => "solid",
    }
}

plan_struct! {
    pub struct Line {
        req w: LineWidth,
        req solid: Color,
    }
}

plan_struct! {
    pub struct Color {
        opt rgb: Rgb,
        opt scheme: Token<SchemeColor>,
        opt alpha: Alpha,
    }
}

impl Color {
    pub fn spec(&self, path: &str) -> Result<ColorSpec> {
        let color = match (&self.rgb, self.scheme) {
            (Some(s), None) => {
                if s.0.len() != 6 || !s.0.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid(&format!("{path}/rgb"), "expected six hex digits"));
                }
                let [_, r, g, b] = u32::from_str_radix(&s.0, 16).unwrap().to_be_bytes();
                WriteColor::Rgb([r, g, b])
            }
            (None, Some(s)) => WriteColor::Scheme(s.0),
            _ => return Err(invalid(path, "expected exactly one of rgb and scheme")),
        };
        let transforms = self.alpha.into_iter().map(|a| ColorTransform::Alpha(a.0 as i32)).collect();
        Ok(ColorSpec { color, transforms })
    }
}

plan_struct! {
    #[derive(Default)]
    pub struct Body {
        opt anchor: Token<dml::TextAnchoringTypeValues>,
        opt insets: [Inset; 4],
        opt wrap: Wrap,
        opt autofit: Fit,
    }
}

plan_string_enum! {
    pub enum Wrap {
        Square => "square",
        None => "none",
    }
}

plan_string_enum! {
    pub enum Fit {
        None => "none",
        Normal => "normal",
        Shape => "shape",
    }
}

plan_struct! {
    pub struct Paragraph {
        opt align: Token<dml::TextAlignmentTypeValues>,
        opt level: OutlineLevel,
        req runs: Vec<Run>,
    }
}

plan_struct! {
    pub struct Run {
        req text: String,
        opt sz: FontSize,
        opt b: bool,
        opt i: bool,
        opt u: Token<dml::TextUnderlineValues>,
        opt color: Color,
        opt font: String,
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
            if !matches!(path.rsplit('/').next(), Some("slides" | "objects" | "paragraphs" | "runs" | "insets")) {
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
    let plan: Plan = serde_path_to_error::deserialize(&mut de).map_err(|e| {
        let mut path = String::new();
        for segment in e.path() {
            match segment {
                Segment::Seq { index } => path.push_str(&format!("/{index}")),
                Segment::Map { key } => path = pointer(&path, key),
                Segment::Enum { variant } => path = pointer(&path, variant),
                Segment::Unknown => {}
            }
        }
        let msg = e.inner().to_string();
        let code = if msg.starts_with("out of range:") { "ValueOutOfRange" } else { "InvalidPlan" };
        error(code, &path, msg)
    })?;
    let json = json.map_err(|e| invalid("", &e.to_string()))?;
    if json.get("base").is_none() {
        return Err(invalid("/base", "missing base"));
    }
    if plan.version.0 != PLAN_VERSION {
        return Err(error("UnsupportedVersion", "/version", format!("expected plan version {PLAN_VERSION}")));
    }
    if let Some(base) = &plan.base
        && (base.sha256.0.len() != 64 || !base.sha256.0.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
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
