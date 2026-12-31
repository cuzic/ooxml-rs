//! Plan version 1 (ADR-0038 §1): the types, and everything that can be refused
//! before the document is touched.
use ooxml_core::value::first_invalid_xml_char;
use ooxml_docx as docx;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::Value;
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

fn invalid(path: &str, message: &str) -> BuildError {
    error("InvalidPlan", path, message)
}

/// An integer in `MIN..=MAX` (both sides checked; `ValueOutOfRange` otherwise).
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
impl<const MIN: i64, const MAX: i64> schemars::JsonSchema for Number<MIN, MAX> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Number_{MIN}_{MAX}").replace('-', "m").into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "integer", "minimum": MIN, "maximum": MAX })
    }
}

/// shortcut: Word's own 22-inch page limit stands in for every twips field;
/// narrow per field if a unit needs it.
type Twips = Number<0, 31_680>;
type SignedTwips = Number<{ -31_680 }, 31_680>;
type PageDim = Number<1, 31_680>;

// A string enum: the plan spelling is the OOXML spelling, `docx()` is the
// ooxml-docx value. Written out once so the schema, the decoder and the
// mapping cannot drift.
macro_rules! mirror {
    ($(#[$m:meta])* $name:ident => $target:ty { $($v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Deserialize)]
        #[cfg_attr(test, derive(schemars::JsonSchema))]
        pub enum $name { $(#[serde(rename = $s)] $v),+ }
        impl $name {
            pub(crate) fn docx(self) -> $target { match self { $(Self::$v => <$target>::$v),+ } }
        }
    };
}

mirror!(Underline => docx::Underline {
    Single = "single", Words = "words", Double = "double", Thick = "thick", Dotted = "dotted",
    DottedHeavy = "dottedHeavy", Dash = "dash", DashedHeavy = "dashedHeavy", DashLong = "dashLong",
    DashLongHeavy = "dashLongHeavy", DotDash = "dotDash", DashDotHeavy = "dashDotHeavy",
    DotDotDash = "dotDotDash", DashDotDotHeavy = "dashDotDotHeavy", Wave = "wave",
    WavyHeavy = "wavyHeavy", WavyDouble = "wavyDouble", None = "none",
});
mirror!(Highlight => docx::Highlight {
    Black = "black", Blue = "blue", Cyan = "cyan", Green = "green", Magenta = "magenta", Red = "red",
    Yellow = "yellow", White = "white", DarkBlue = "darkBlue", DarkCyan = "darkCyan",
    DarkGreen = "darkGreen", DarkMagenta = "darkMagenta", DarkRed = "darkRed",
    DarkYellow = "darkYellow", DarkGray = "darkGray", LightGray = "lightGray", None = "none",
});
mirror!(Jc => docx::Alignment {
    Left = "left", Center = "center", Right = "right", Both = "both", Distribute = "distribute",
});
mirror!(Orient => docx::Orientation { Portrait = "portrait", Landscape = "landscape" });
mirror!(SectionType => docx::SectionBreak {
    NextPage = "nextPage", Continuous = "continuous", EvenPage = "evenPage", OddPage = "oddPage",
});
mirror!(BreakType => docx::BreakKind { Line = "line", Page = "page", Column = "column" });

#[derive(Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub enum LineRule {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "exact")]
    Exact,
    #[serde(rename = "atLeast")]
    AtLeast,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Plan {
    pub version: i64,
    /// `null` for the blank base; the key itself is required.
    #[cfg_attr(test, schemars(required, schema_with = "nullable_base"))]
    pub base: Option<Base>,
    pub created: String,
    #[serde(default)]
    pub props: Props,
    pub settings: Option<Settings>,
    pub sections: Vec<Section>,
}

#[cfg(test)]
fn nullable_base(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "anyOf": [g.subschema_for::<Base>(), { "type": "null" }] })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Base {
    pub sha256: String,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Props {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
    pub last_modified_by: Option<String>,
}

impl Props {
    /// `(core.xml key, value)` for each assigned property, in a fixed order.
    pub fn assigned(&self) -> Vec<(&'static str, &str)> {
        [
            ("title", &self.title), ("subject", &self.subject), ("creator", &self.creator),
            ("keywords", &self.keywords), ("description", &self.description),
            ("lastModifiedBy", &self.last_modified_by),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.as_deref().map(|v| (key, v)))
        .collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Section {
    pub page: Option<Page>,
    #[serde(rename = "type")]
    pub kind: Option<SectionType>,
    pub columns: Option<Columns>,
    pub page_numbers: Option<PageNumbers>,
    pub headers: Option<Stories>,
    pub footers: Option<Stories>,
    pub title_page: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Page {
    pub w: Option<PageDim>,
    pub h: Option<PageDim>,
    pub orient: Option<Orient>,
    pub margin: Option<Margin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Margin {
    pub top: SignedTwips,
    pub right: Twips,
    pub bottom: SignedTwips,
    pub left: Twips,
    pub header: Twips,
    pub footer: Twips,
    pub gutter: Twips,
}

pub enum Block {
    Paragraph(Paragraph),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Paragraph {
    pub style: Option<String>,
    pub p_pr: Option<PPr>,
    pub inlines: Vec<Inline>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct PPr {
    pub jc: Option<Jc>,
    pub spacing: Option<Spacing>,
    pub ind: Option<Ind>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Spacing {
    pub before: Option<Twips>,
    pub after: Option<Twips>,
    pub line: Option<Twips>,
    pub line_rule: Option<LineRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Ind {
    pub left: Option<SignedTwips>,
    pub right: Option<SignedTwips>,
    pub first_line: Option<Twips>,
    pub hanging: Option<Twips>,
}

mirror!(NumberFormat => docx::NumberFormat {
    Decimal = "decimal",
    UpperRoman = "upperRoman",
    LowerRoman = "lowerRoman",
    UpperLetter = "upperLetter",
    LowerLetter = "lowerLetter",
    Ordinal = "ordinal",
    CardinalText = "cardinalText",
    OrdinalText = "ordinalText",
    Hex = "hex",
    Chicago = "chicago",
    IdeographDigital = "ideographDigital",
    JapaneseCounting = "japaneseCounting",
    Aiueo = "aiueo",
    Iroha = "iroha",
    DecimalFullWidth = "decimalFullWidth",
    DecimalHalfWidth = "decimalHalfWidth",
    JapaneseLegal = "japaneseLegal",
    JapaneseDigitalTenThousand = "japaneseDigitalTenThousand",
    DecimalEnclosedCircle = "decimalEnclosedCircle",
    DecimalFullWidth2 = "decimalFullWidth2",
    AiueoFullWidth = "aiueoFullWidth",
    IrohaFullWidth = "irohaFullWidth",
    DecimalZero = "decimalZero",
    Bullet = "bullet",
    Ganada = "ganada",
    Chosung = "chosung",
    DecimalEnclosedFullstop = "decimalEnclosedFullstop",
    DecimalEnclosedParen = "decimalEnclosedParen",
    DecimalEnclosedCircleChinese = "decimalEnclosedCircleChinese",
    IdeographEnclosedCircle = "ideographEnclosedCircle",
    IdeographTraditional = "ideographTraditional",
    IdeographZodiac = "ideographZodiac",
    IdeographZodiacTraditional = "ideographZodiacTraditional",
    TaiwaneseCounting = "taiwaneseCounting",
    IdeographLegalTraditional = "ideographLegalTraditional",
    TaiwaneseCountingThousand = "taiwaneseCountingThousand",
    TaiwaneseDigital = "taiwaneseDigital",
    ChineseCounting = "chineseCounting",
    ChineseLegalSimplified = "chineseLegalSimplified",
    ChineseCountingThousand = "chineseCountingThousand",
    KoreanDigital = "koreanDigital",
    KoreanCounting = "koreanCounting",
    KoreanLegal = "koreanLegal",
    KoreanDigital2 = "koreanDigital2",
    VietnameseCounting = "vietnameseCounting",
    RussianLower = "russianLower",
    RussianUpper = "russianUpper",
    None = "none",
    NumberInDash = "numberInDash",
    Hebrew1 = "hebrew1",
    Hebrew2 = "hebrew2",
    ArabicAlpha = "arabicAlpha",
    ArabicAbjad = "arabicAbjad",
    HindiVowels = "hindiVowels",
    HindiConsonants = "hindiConsonants",
    HindiNumbers = "hindiNumbers",
    HindiCounting = "hindiCounting",
    ThaiLetters = "thaiLetters",
    ThaiNumbers = "thaiNumbers",
    ThaiCounting = "thaiCounting",
    BahtText = "bahtText",
    DollarText = "dollarText",
});
mirror!(PageField => docx::FieldSpec {
    Page = "page", NumPages = "numPages", SectionPages = "sectionPages",
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Settings {
    pub even_and_odd_headers: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Stories {
    pub default: Option<Story>,
    pub first: Option<Story>,
    pub even: Option<Story>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Story {
    pub blocks: Vec<Block>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct PageNumbers {
    pub start: Option<Number<0, 4294967295>>,
    pub fmt: Option<NumberFormat>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Columns {
    pub count: Number<1, 65535>,
    pub space: Option<Twips>,
    pub separate: Option<bool>,
    pub equal_width: Option<bool>,
    #[serde(default)]
    pub children: Vec<Column>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Column {
    pub width: Twips,
    pub space: Option<Twips>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Field {
    pub field: PageField,
    pub r_pr: Option<RPr>,
}

pub enum Inline {
    Field(Field),
    Run(Run),
    Break(Break),
    Tab(Tab),
}

// `kind` is the tag of Block and Inline. serde's own internally tagged enums buffer the
// object and lose the path of an error inside it, so these decode in two steps and carry
// the inner path in the message as `@/path@message` (see `located`).
fn tagged<E: Error>(value: Value, kinds: &[&str]) -> std::result::Result<(String, Value), E> {
    let Value::Object(mut map) = value else {
        return Err(E::custom("invalid type: expected an object"));
    };
    let Some(Value::String(kind)) = map.remove("kind") else {
        return Err(E::custom("missing field `kind`"));
    };
    if !kinds.contains(&kind.as_str()) {
        return Err(E::custom(format!("@/kind@unknown variant `{kind}`, expected one of {kinds:?}")));
    }
    Ok((kind, Value::Object(map)))
}

fn decode<T: serde::de::DeserializeOwned, E: Error>(value: Value) -> std::result::Result<T, E> {
    serde_path_to_error::deserialize(value).map_err(|e| {
        let (path, message) = located(e.path(), &e.inner().to_string());
        E::custom(format!("@{path}@{message}"))
    })
}

impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let (_, value) = tagged(Value::deserialize(d)?, &["paragraph"])?;
        decode(value).map(Block::Paragraph)
    }
}

impl<'de> Deserialize<'de> for Inline {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let (kind, value) = tagged(Value::deserialize(d)?, &["run", "break", "tab", "field"])?;
        match kind.as_str() {
            "field" => decode(value).map(Inline::Field),
            "run" => decode(value).map(Inline::Run),
            "break" => decode(value).map(Inline::Break),
            _ => decode(value).map(Inline::Tab),
        }
    }
}

#[cfg(test)]
mod schema_of_tagged {
    use super::*;
    use schemars::{JsonSchema, Schema, SchemaGenerator};
    use std::borrow::Cow;

    #[derive(JsonSchema)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    #[allow(dead_code)]
    enum BlockSchema { Paragraph(Paragraph) }

    #[derive(JsonSchema)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    #[allow(dead_code)]
    enum InlineSchema { Field(Field), Run(Run), Break(Break), Tab(Tab) }

    impl JsonSchema for Block {
        fn schema_name() -> Cow<'static, str> { "Block".into() }
        fn json_schema(g: &mut SchemaGenerator) -> Schema { BlockSchema::json_schema(g) }
    }
    impl JsonSchema for Inline {
        fn schema_name() -> Cow<'static, str> { "Inline".into() }
        fn json_schema(g: &mut SchemaGenerator) -> Schema { InlineSchema::json_schema(g) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Run {
    pub text: String,
    pub r_pr: Option<RPr>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Break {
    #[serde(rename = "type")]
    pub kind: BreakType,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Tab {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct RPr {
    pub b: Option<bool>,
    pub i: Option<bool>,
    pub strike: Option<bool>,
    pub u: Option<Underline>,
    /// Six hex digits, or `auto`.
    pub color: Option<String>,
    /// Half-points.
    pub sz: Option<Number<1, 3_276>>,
    pub font: Option<Font>,
    pub highlight: Option<Highlight>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Font {
    pub ascii: Option<String>,
    pub h_ansi: Option<String>,
    pub east_asia: Option<String>,
    pub cs: Option<String>,
}

// ---------------------------------------------------------------- decoding

fn pointer(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

/// Fields and kinds the ADR §1 sketch has that a later unit adds (spec: refused
/// with `UnsupportedInUnit` until then). Any other unknown field or kind is refused the same way.
const LATER_FIELDS: &[&str] = &[
    "styles", "abstractNums", "nums", "footnotes",
    "numbering", "border", "shading", "tabs",
];
const LATER_KINDS: &[&str] = &["table", "toc", "image", "hyperlink", "bookmark", "footnoteRef"];

/// Fields whose value must be a JSON string. Derived enum decoders would also
/// take `{"left": null}`.
const STRING_FIELDS: &[&str] = &["fmt", "field", "jc", "orient", "type", "u", "highlight", "lineRule", "color", "kind"];
/// The only arrays of the wire format; derived struct decoders would otherwise take positional ones.
const ARRAY_FIELDS: &[&str] = &["sections", "blocks", "inlines", "children"];

/// Later-unit fields and kinds anywhere in the plan, before any shape check
/// (a `nums: []` is unsupported, not a misplaced array).
fn check_unsupported(value: &Value, path: &str) -> Result<()> {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(kind)) = map.get("kind")
                && LATER_KINDS.contains(&kind.as_str())
            {
                return Err(error("UnsupportedInUnit", &pointer(path, "kind"), format!("kind {kind:?} is not supported in this unit")));
            }
            if let Some(key) = map.keys().find(|k| LATER_FIELDS.contains(&k.as_str())) {
                return Err(error("UnsupportedInUnit", &pointer(path, key), "not supported in this unit"));
            }
            map.iter().try_for_each(|(k, v)| check_unsupported(v, &pointer(path, k)))
        }
        Value::Array(items) => items.iter().enumerate().try_for_each(|(i, v)| check_unsupported(v, &format!("{path}/{i}"))),
        _ => Ok(()),
    }
}

fn check_json(value: &Value, path: &str) -> Result<()> {
    let last = path.rsplit('/').next().unwrap_or("");
    match value {
        Value::Object(map) => {
            if STRING_FIELDS.contains(&last) {
                return Err(invalid(path, "expected a string"));
            }
            for (key, child) in map {
                check_json(child, &pointer(path, key))?;
            }
        }
        Value::Array(items) => {
            if !ARRAY_FIELDS.contains(&last) {
                return Err(invalid(path, "unexpected array"));
            }
            for (i, child) in items.iter().enumerate() {
                check_json(child, &format!("{path}/{i}"))?;
            }
        }
        Value::String(s) if first_invalid_xml_char(s).is_some() => {
            return Err(error("InvalidXmlChar", path, "character forbidden in XML 1.0"));
        }
        _ => {}
    }
    Ok(())
}

fn between_backticks(message: &str) -> Option<&str> {
    let rest = &message[message.find('`')? + 1..];
    Some(&rest[..rest.find('`')?])
}

/// The JSON Pointer serde_path_to_error tracked, followed by the one a nested
/// `decode` put in front of the message (`@/path@message`).
fn located(tracked: &serde_path_to_error::Path, message: &str) -> (String, String) {
    let mut path = String::new();
    for segment in tracked {
        match segment {
            Segment::Seq { index } => path.push_str(&format!("/{index}")),
            Segment::Map { key } => path = pointer(&path, key),
            Segment::Enum { variant } => path = pointer(&path, variant),
            Segment::Unknown => {}
        }
    }
    if let Some(rest) = message.strip_prefix('@')
        && let Some((inner, message)) = rest.split_once('@')
    {
        return (path + inner, message.to_owned());
    }
    (path, message.to_owned())
}

pub fn parse(text: &str) -> Result<Plan> {
    // shortcut: provisional limit shared with ADR-0037 §8, set from spike S1b later
    if text.len() > 16 * 1024 * 1024 {
        return Err(error("PlanTooLarge", "", "plan exceeds 16 MiB"));
    }
    let json: Option<Value> = serde_json::from_str(text).ok();
    if let Some(value) = &json {
        // m2 (PR #846): the version decides which fields exist, so it is checked first.
        if let Some(version) = value.get("version")
            && version.as_i64() != Some(1)
            && (version.is_number() || version.is_string())
        {
            return Err(error("UnsupportedVersion", "/version", "expected plan version 1"));
        }
        check_unsupported(value, "")?;
        check_json(value, "")?;
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let plan: Plan = serde_path_to_error::deserialize(&mut de).map_err(|e| {
        let (path, message) = located(e.path(), &e.inner().to_string());
        let name = between_backticks(&message).unwrap_or("");
        // Fields and kinds outside this unit's subset are refused as unsupported; a wrong type or value stays InvalidPlan.
        if message.starts_with("unknown field") {
            return error("UnsupportedInUnit", &path, "not supported in this unit");
        }
        // `kind` is the tag of Block and Inline only (`Break` and `Section` spell it
        // `type`); a nested decode carries its own path (`@/inlines/0/kind@…`), so the
        // resolved path — not the inner message — decides.
        if message.starts_with("unknown variant") && path.rsplit('/').next() == Some("kind") {
            return error("UnsupportedInUnit", &path, format!("kind {name:?} is not supported in this unit"));
        }
        let code = if message.starts_with("out of range:") { "ValueOutOfRange" } else { "InvalidPlan" };
        error(code, &path, message)
    })?;
    if plan.version != 1 {
        return Err(error("UnsupportedVersion", "/version", "expected plan version 1"));
    }
    if !json.as_ref().is_some_and(|v| v.get("base").is_some()) {
        return Err(invalid("/base", "missing base"));
    }
    if let Some(base) = &plan.base
        && (base.sha256.len() != 64 || !base.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    {
        return Err(invalid("/base/sha256", "expected 64 lowercase hex digits"));
    }
    Ok(plan)
}

/// `YYYY-MM-DDTHH:MM:SSZ`, a real calendar date at or after 1970.
pub fn valid_timestamp(s: &str) -> bool {
    let shape = b"0000-00-00T00:00:00Z";
    if s.len() != shape.len() || !s.bytes().zip(shape).all(|(b, &c)| if c == b'0' { b.is_ascii_digit() } else { b == c }) {
        return false;
    }
    let field = |a: usize, b: usize| s[a..b].parse::<u32>().unwrap_or(u32::MAX);
    let (year, month, day) = (field(0, 4), field(5, 7), field(8, 10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    year >= 1970
        && (1..=12).contains(&month)
        && (1..=days[month as usize - 1]).contains(&day)
        && field(11, 13) < 24
        && field(14, 16) < 60
        && field(17, 19) < 60
}

// ---------------------------------------------------------------- conversion

fn color(s: &str, path: &str) -> Result<docx::Color> {
    if s == "auto" {
        return Ok(docx::Color::Auto);
    }
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(path, "expected six hex digits or \"auto\""));
    }
    let [_, r, g, b] = u32::from_str_radix(s, 16).unwrap().to_be_bytes();
    Ok(docx::Color::Rgb(r, g, b))
}

fn prop<T>(value: Option<T>) -> docx::Prop<T> {
    value.map_or(docx::Prop::Keep, docx::Prop::Set)
}

impl RPr {
    pub fn format(&self, path: &str) -> Result<docx::RunFormat> {
        let font = |slot: &Option<String>| prop(slot.clone());
        let fonts = self.font.as_ref().map(|f| docx::FontSlots {
            ascii: font(&f.ascii), h_ansi: font(&f.h_ansi), east_asia: font(&f.east_asia), cs: font(&f.cs),
        });
        Ok(docx::RunFormat {
            bold: prop(self.b),
            italic: prop(self.i),
            strike: prop(self.strike),
            underline: prop(self.u.map(Underline::docx)),
            color: prop(self.color.as_deref().map(|c| color(c, &format!("{path}/color"))).transpose()?),
            size: prop(self.sz.and_then(|n| docx::HalfPoints::new(n.0 as u16))),
            highlight: prop(self.highlight.map(Highlight::docx)),
            fonts: fonts.unwrap_or_default(),
            ..Default::default()
        })
    }
}

impl PPr {
    pub fn format(&self, path: &str) -> Result<docx::ParagraphFormat> {
        let mut f = docx::ParagraphFormat {
            alignment: prop(self.jc.map(Jc::docx)),
            keep_next: prop(self.keep_next),
            keep_lines: prop(self.keep_lines),
            page_break_before: prop(self.page_break_before),
            ..Default::default()
        };
        if let Some(s) = &self.spacing {
            f.space_before = prop(s.before.map(|n| n.0 as u32));
            f.space_after = prop(s.after.map(|n| n.0 as u32));
            f.line_spacing = match (s.line, s.line_rule) {
                (None, None) => docx::Prop::Keep,
                (None, Some(_)) => return Err(invalid(&format!("{path}/spacing/lineRule"), "lineRule needs line")),
                (Some(n), rule) => docx::Prop::Set(match rule.unwrap_or(LineRule::Auto) {
                    LineRule::Auto => docx::LineSpacing::Auto(n.0 as u32),
                    LineRule::Exact => docx::LineSpacing::Exact(n.0 as u32),
                    LineRule::AtLeast => docx::LineSpacing::AtLeast(n.0 as u32),
                }),
            };
        }
        if let Some(i) = &self.ind {
            f.indent_left = prop(i.left.map(|n| n.0 as i32));
            f.indent_right = prop(i.right.map(|n| n.0 as i32));
            f.first_line = match (i.first_line, i.hanging) {
                (Some(_), Some(_)) => return Err(invalid(&format!("{path}/ind"), "firstLine and hanging exclude each other")),
                (Some(n), None) => docx::Prop::Set(docx::FirstLine::Indent(n.0 as u32)),
                (None, Some(n)) => docx::Prop::Set(docx::FirstLine::Hanging(n.0 as u32)),
                (None, None) => docx::Prop::Keep,
            };
        }
        Ok(f)
    }
}

impl Paragraph {
    pub fn new_paragraph(&self, path: &str) -> Result<docx::NewParagraph> {
        let mut runs = Vec::with_capacity(self.inlines.len());
        for (i, inline) in self.inlines.iter().enumerate() {
            let at = format!("{path}/inlines/{i}");
            runs.push(match inline {
                // Temporary formatted anchor, emptied before inserting the field.
                Inline::Field(field) => docx::NewRun {
                    pieces: vec![docx::RunPiece::Text(" ".into())],
                    format: field.r_pr.as_ref().map(|r| r.format(&format!("{at}/rPr"))).transpose()?.unwrap_or_default(),
                    ..Default::default()
                },
                Inline::Run(run) => {
                    if run.text.is_empty() {
                        return Err(invalid(&format!("{at}/text"), "expected non-empty text"));
                    }
                    let format = run.r_pr.as_ref().map(|r| r.format(&format!("{at}/rPr"))).transpose()?;
                    docx::NewRun {
                        pieces: vec![docx::RunPiece::Text(run.text.clone())],
                        format: format.unwrap_or_default(),
                        ..Default::default()
                    }
                }
                Inline::Break(b) => docx::NewRun { pieces: vec![docx::RunPiece::Break(b.kind.docx())], ..Default::default() },
                Inline::Tab(_) => docx::NewRun { pieces: vec![docx::RunPiece::Tab], ..Default::default() },
            });
        }
        let format = self.p_pr.as_ref().map(|p| p.format(&format!("{path}/pPr"))).transpose()?;
        Ok(docx::NewParagraph { style: self.style.clone(), format: format.unwrap_or_default(), runs })
    }
}

impl Section {
    pub fn format(&self, path: &str) -> Result<docx::SectionFormat> {
        let mut f = docx::SectionFormat {
            kind: prop(self.kind.map(SectionType::docx)),
            title_page: prop(self.title_page),
            ..Default::default()
        };
        if let Some(n) = &self.page_numbers {
            f.page_numbering.start = prop(n.start.map(|v| v.0 as u32));
            f.page_numbering.format = prop(n.fmt.map(NumberFormat::docx));
        }
        if let Some(c) = &self.columns {
            let equal_width = c.equal_width.unwrap_or(c.children.is_empty());
            let expected = if equal_width { 0 } else { c.count.0 as usize };
            if c.children.len() != expected || expected > 45 {
                return Err(invalid(&format!("{path}/columns/children"), "expected up to 45 explicit widths, one per unequal column"));
            }
            f.columns = docx::Prop::Set(docx::Columns {
                count: c.count.0 as u16,
                space: c.space.map(|v| v.0 as u32),
                separator: c.separate.unwrap_or(false),
                equal_width,
                widths: c.children.iter().map(|v| docx::Column {
                    width: v.width.0 as u32, space: v.space.map(|n| n.0 as u32),
                }).collect(),
            });
        }
        if let Some(page) = &self.page {
            match (page.w, page.h, page.orient) {
                (Some(w), Some(h), orient) => {
                    f.page_size = docx::Prop::Set(docx::PageSize {
                        width: w.0 as u32, height: h.0 as u32, orientation: orient.map(Orient::docx),
                    });
                }
                (None, None, None) => {}
                _ => return Err(invalid(&format!("{path}/page"), "w and h are given together, and orient needs both")),
            }
            if let Some(m) = &page.margin {
                f.margins = docx::Prop::Set(docx::PageMargins {
                    top: m.top.0 as i32, right: m.right.0 as u32, bottom: m.bottom.0 as i32, left: m.left.0 as u32,
                    header: m.header.0 as u32, footer: m.footer.0 as u32, gutter: m.gutter.0 as u32,
                });
            }
        }
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    /// `OOXML_UPDATE_SCHEMA=1 cargo test -p ooxml-docx-wasm schema` rewrites the file.
    #[test]
    fn schema_file_matches_the_types() {
        let schema = schemars::schema_for!(super::Plan);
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
}
