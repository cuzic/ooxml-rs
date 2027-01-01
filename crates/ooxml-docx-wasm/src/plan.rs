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
            fn docx(self) -> $target { match self { $(Self::$v => <$target>::$v),+ } }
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
mirror!(LevelFormat => docx::NumberFormat {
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
mirror!(LevelJc => docx::Alignment { Left = "left", Center = "center", Right = "right" });
mirror!(Jc => docx::Alignment {
    Left = "left", Center = "center", Right = "right", Both = "both", Distribute = "distribute",
});
mirror!(Orient => docx::Orientation { Portrait = "portrait", Landscape = "landscape" });
mirror!(SectionType => docx::SectionBreak {
    NextPage = "nextPage", Continuous = "continuous", EvenPage = "evenPage", OddPage = "oddPage",
});
mirror!(BorderStyle => docx::BorderStyle {
    Single = "single", DashDotStroked = "dashDotStroked", Dashed = "dashed", DashSmallGap = "dashSmallGap",
    DotDash = "dotDash", DotDotDash = "dotDotDash", Dotted = "dotted", Double = "double",
    DoubleWave = "doubleWave", Inset = "inset", Nil = "nil", None = "none", Outset = "outset", Thick = "thick",
    ThickThinLargeGap = "thickThinLargeGap", ThickThinMediumGap = "thickThinMediumGap",
    ThickThinSmallGap = "thickThinSmallGap", ThinThickLargeGap = "thinThickLargeGap",
    ThinThickMediumGap = "thinThickMediumGap", ThinThickSmallGap = "thinThickSmallGap",
    ThinThickThinLargeGap = "thinThickThinLargeGap", ThinThickThinMediumGap = "thinThickThinMediumGap",
    ThinThickThinSmallGap = "thinThickThinSmallGap", ThreeDEmboss = "threeDEmboss",
    ThreeDEngrave = "threeDEngrave", Triple = "triple", Wave = "wave",
});
mirror!(ShadingType => docx::ShadingPattern {
    Clear = "clear", DiagCross = "diagCross", DiagStripe = "diagStripe", HorzCross = "horzCross",
    HorzStripe = "horzStripe", Nil = "nil", Pct5 = "pct5", Pct10 = "pct10", Pct12 = "pct12", Pct15 = "pct15",
    Pct20 = "pct20", Pct25 = "pct25", Pct30 = "pct30", Pct35 = "pct35", Pct37 = "pct37", Pct40 = "pct40",
    Pct45 = "pct45", Pct50 = "pct50", Pct55 = "pct55", Pct60 = "pct60", Pct62 = "pct62", Pct65 = "pct65",
    Pct70 = "pct70", Pct75 = "pct75", Pct80 = "pct80", Pct85 = "pct85", Pct87 = "pct87", Pct90 = "pct90",
    Pct95 = "pct95", ReverseDiagStripe = "reverseDiagStripe", Solid = "solid", ThinDiagCross = "thinDiagCross",
    ThinDiagStripe = "thinDiagStripe", ThinHorzCross = "thinHorzCross",
    ThinReverseDiagStripe = "thinReverseDiagStripe", ThinVertStripe = "thinVertStripe",
    VertStripe = "vertStripe",
});
mirror!(TabType => docx::TabKind {
    Left = "left", Right = "right", Center = "center", Bar = "bar", Clear = "clear", Decimal = "decimal",
    End = "end", Num = "num", Start = "start",
});
mirror!(LeaderType => docx::TabLeader {
    Dot = "dot", Hyphen = "hyphen", MiddleDot = "middleDot", None = "none", Underscore = "underscore",
});
mirror!(VertAlign => docx::VertAlign { Superscript = "superscript", Subscript = "subscript" });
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
    /// The images' bytes: this lists their lengths; the bytes follow in one buffer (`build_media`).
    #[serde(default)]
    pub media: Vec<MediaRef>,
    pub settings: Option<Settings>,
    #[serde(default, rename = "abstractNums")]
    pub abstract_nums: Vec<AbstractNum>,
    #[serde(default)]
    pub nums: Vec<Num>,
    pub styles: Option<Styles>,
    /// Notes by key (ADR-0038 §1); a body reference names one by `key`.
    #[serde(default)]
    pub footnotes: Vec<Note>,
    #[serde(default)]
    pub endnotes: Vec<Note>,
    pub sections: Vec<Section>,
}

/// A note's content: paragraphs (and their hyperlinks, fields, bookmarks and lists), no tables or TOC.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Note {
    pub key: String,
    pub blocks: Vec<Block>,
}

/// A reference to a note of the same kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct NoteRef {
    pub key: String,
}

/// Total media bytes one plan may carry.
/// shortcut: provisional, like the 16 MiB plan limit; set from spike S1b later.
pub const MAX_MEDIA_BYTES: i64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct MediaRef {
    /// Above `MAX_MEDIA_BYTES` is `PlanTooLarge` (`split_media`), not a field error.
    pub len: Number<1, { u32::MAX as i64 }>,
}

/// OOXML ST_PositiveCoordinate upper bound (what `insert_image` accepts).
type Emu = Number<1, 27_273_042_316_900>;
type Angle = Number<{ i32::MIN as i64 }, { i32::MAX as i64 }>;

#[derive(Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub enum ImageType {
    #[serde(rename = "png")]
    Png,
    #[serde(rename = "jpg")]
    Jpg,
    #[serde(rename = "gif")]
    Gif,
    #[serde(rename = "bmp")]
    Bmp,
}

impl ImageType {
    /// The signature test of `type` against the bytes (the sniffing itself is ooxml-docx's).
    pub fn matches(self, bytes: &[u8]) -> bool {
        match self {
            Self::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Jpg => bytes.starts_with(b"\xff\xd8\xff"),
            Self::Gif => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            Self::Bmp => bytes.starts_with(b"BM"),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Image {
    /// Index into the plan's `media`.
    pub media: Number<0, { u32::MAX as i64 }>,
    pub r#type: ImageType,
    pub cx: Emu,
    pub cy: Emu,
    /// 60,000ths of a degree (`a:xfrm/@rot`); 0 or absent writes nothing.
    pub rotation: Option<Angle>,
    pub flip_h: Option<bool>,
    pub flip_v: Option<bool>,
    pub alt: Option<Alt>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Alt {
    pub name: Option<String>,
    pub description: Option<String>,
    pub title: Option<String>,
}

mirror!(StyleType => docx::StyleKind { Paragraph = "paragraph", Character = "character" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Styles {
    pub doc_defaults: Option<DocDefaults>,
    #[serde(default)]
    pub replace: Vec<Style>,
    #[serde(default)]
    pub add: Vec<Style>,
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct DocDefaults {
    pub r_pr: Option<RPr>,
    pub p_pr: Option<PPr>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Style {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: StyleType,
    pub based_on: Option<String>,
    pub next: Option<String>,
    pub link: Option<String>,
    pub quick_format: Option<bool>,
    /// ADR-0038 §4 (`Document.load`): a Word built-in style the base lacks, added under its built-in name.
    pub builtin: Option<bool>,
    pub ui_priority: Option<u32>,
    pub semi_hidden: Option<bool>,
    pub unhide_when_used: Option<bool>,
    pub superscript: Option<bool>,
    pub r_pr: Option<RPr>,
    pub p_pr: Option<PPr>,
}

pub fn formats(run: Option<&RPr>, para: Option<&PPr>, path: &str) -> Result<(docx::RunFormat, docx::ParagraphFormat)> {
    Ok((
        run.map(|r| r.format(&format!("{path}/rPr"))).transpose()?.unwrap_or_default(),
        para.map(|p| p.format(&format!("{path}/pPr"))).transpose()?.unwrap_or_default(),
    ))
}

impl Style {
    pub fn spec(&self, path: &str) -> Result<docx::StyleSpec<'_>> {
        let (mut run, paragraph) = formats(self.r_pr.as_ref(), self.p_pr.as_ref(), path)?;
        if self.superscript == Some(true) {
            run.vert_align = prop(Some(docx::VertAlign::Superscript));
        }
        Ok(docx::StyleSpec {
            kind: self.kind.docx(), name: &self.name, id: Some(&self.id),
            based_on: self.based_on.as_deref(), next: self.next.as_deref(), link: self.link.as_deref(),
            quick_format: self.quick_format, ui_priority: self.ui_priority,
            semi_hidden: self.semi_hidden, unhide_when_used: self.unhide_when_used,
            run, paragraph,
        })
    }
}

/// `settings` of the plan (ADR-0038 §1): `defaultTabStop` is a later unit.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Settings {
    pub update_fields: Option<bool>,
    pub even_and_odd_headers: Option<bool>,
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
    pub title_page: Option<bool>,
    pub columns: Option<Columns>,
    pub page_numbers: Option<PageNumbers>,
    pub headers: Option<Stories>,
    pub footers: Option<Stories>,
    pub blocks: Vec<Block>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Stories {
    pub default: Option<Story>,
    pub first: Option<Story>,
    pub even: Option<Story>,
}

/// A header or footer. Only paragraphs of runs, breaks, tabs and page fields in this unit.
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
    pub fmt: Option<LevelFormat>,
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

#[path = "table.rs"]
mod table;
use table::Table;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Toc {
    alias: String,
    switches: Switches,
    fill: Fill,
    cached_entries: Option<Vec<Entry>>,
    begin_dirty: Option<bool>,
    tab_leader: Option<Leader>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
enum Fill { FromHeadings, Empty, Cached }

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
enum Leader { None, Dot, Hyphen, MiddleDot, Underscore }

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct StyleLevel { style_name: String, level: u8 }

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct Entry { title: String, level: u8, page: Option<u32>, href: Option<String> }

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct Switches {
    caption_label: Option<String>,
    entries_from_bookmark: Option<String>,
    caption_label_including_numbers: Option<String>,
    sequence_and_page_numbers_separator: Option<String>,
    tc_field_identifier: Option<String>,
    hyperlink: Option<bool>,
    tc_field_level_range: Option<String>,
    page_numbers_entry_levels_range: Option<String>,
    heading_style_range: Option<String>,
    entry_and_page_number_separator: Option<String>,
    seq_field_identifier_for_prefix: Option<String>,
    styles_with_levels: Option<Vec<StyleLevel>>,
    use_applied_paragraph_outline_level: Option<bool>,
    preserve_tab_in_entries: Option<bool>,
    preserve_new_line_in_entries: Option<bool>,
    hide_tab_and_page_numbers_in_web_view: Option<bool>,
}

impl Toc {
    pub fn spec(&self, loaded: bool, path: &str) -> Result<docx::TocSpec> {
        let content = match (&self.fill, &self.cached_entries) {
            (Fill::Cached, Some(entries)) => docx::TocContent::Cached(entries.iter().map(|e| docx::TocEntry {
                title: e.title.clone(), level: e.level, page: e.page, href: e.href.clone(),
            }).collect()),
            (Fill::Empty, None) if loaded => docx::TocContent::Empty,
            (Fill::FromHeadings, None) if !loaded => docx::TocContent::FromHeadings,
            _ => return Err(invalid(&format!("{path}/fill"), "TOC fill disagrees with base or cache")),
        };
        let range = |value: &Option<String>, key: &str| value.as_ref().map(|v| match v.as_bytes() {
            [a @ b'1'..=b'9', b'-', b @ b'1'..=b'9'] if a <= b => Ok((a - b'0', b - b'0')),
            _ => Err(invalid(&format!("{path}/switches/{key}"), "expected an ascending range within 1-9")),
        }).transpose();
        let s = &self.switches;
        Ok(docx::TocSpec {
            alias: self.alias.clone(), content, begin_dirty: self.begin_dirty,
            tab_leader: match self.tab_leader {
                None | Some(Leader::Dot) => docx::TabLeader::Dot,
                Some(Leader::None) => docx::TabLeader::None,
                Some(Leader::Hyphen) => docx::TabLeader::Hyphen,
                Some(Leader::MiddleDot) => docx::TabLeader::MiddleDot,
                Some(Leader::Underscore) => docx::TabLeader::Underscore,
            },
            switches: docx::TocSwitches {
                caption_label: s.caption_label.clone(),
                entries_from_bookmark: s.entries_from_bookmark.clone(),
                caption_label_including_numbers: s.caption_label_including_numbers.clone(),
                sequence_and_page_numbers_separator: s.sequence_and_page_numbers_separator.clone(),
                tc_field_identifier: s.tc_field_identifier.clone(),
                hyperlink: s.hyperlink.unwrap_or_default(),
                tc_field_level_range: range(&s.tc_field_level_range, "tcFieldLevelRange")?,
                page_numbers_entry_levels_range: range(&s.page_numbers_entry_levels_range, "pageNumbersEntryLevelsRange")?,
                heading_style_range: range(&s.heading_style_range, "headingStyleRange")?,
                entry_and_page_number_separator: s.entry_and_page_number_separator.clone(),
                seq_field_identifier_for_prefix: s.seq_field_identifier_for_prefix.clone(),
                styles_with_levels: s.styles_with_levels.iter().flatten().map(|x| (x.style_name.clone(), x.level)).collect(),
                use_applied_paragraph_outline_level: s.use_applied_paragraph_outline_level.unwrap_or_default(),
                preserve_tab_in_entries: s.preserve_tab_in_entries.unwrap_or_default(),
                preserve_new_line_in_entries: s.preserve_new_line_in_entries.unwrap_or_default(),
                hide_tab_and_page_numbers_in_web_view: s.hide_tab_and_page_numbers_in_web_view.unwrap_or_default(),
            },
        })
    }
}

pub enum Block {
    Paragraph(Box<Paragraph>),
    Toc(Box<Toc>),
    Table(Box<Table>),
}

type LevelIndex = Number<0, 8>;
type Counter = Number<0, 2147483647>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct AbstractNum {
    #[serde(rename = "ref")]
    pub reference: String,
    pub levels: Vec<Level>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Level {
    pub ilvl: LevelIndex,
    pub fmt: LevelFormat,
    pub text: String,
    pub start: Counter,
    pub jc: LevelJc,
    pub p_pr: Option<PPr>,
    pub r_pr: Option<RPr>,
}

impl Level {
    pub fn spec(&self, path: &str) -> Result<docx::LevelSpec> {
        if self.p_pr.as_ref().is_some_and(|p| p.numbering.is_some()) {
            return Err(error("UnsupportedInUnit", &format!("{path}/pPr/numbering"), "nested numbering"));
        }
        if self.r_pr.as_ref().is_some_and(|r| r.highlight.is_some()) {
            return Err(error("UnsupportedInUnit", &format!("{path}/rPr/highlight"), "highlight on numbering marker"));
        }
        Ok(docx::LevelSpec {
            level: self.ilvl.0 as u8, format: self.fmt.docx(), text: self.text.clone(),
            start: Some(self.start.0 as u32), alignment: Some(self.jc.docx()),
            suffix: None, is_legal: false,
            paragraph: self.p_pr.as_ref().map(|p| p.format(&format!("{path}/pPr"))).transpose()?.unwrap_or_default(),
            run: self.r_pr.as_ref().map(|r| r.format(&format!("{path}/rPr"))).transpose()?.unwrap_or_default(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Num {
    #[serde(rename = "abstract")]
    pub definition: usize,
    pub start_overrides: Vec<(LevelIndex, Counter)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Numbering {
    pub num: usize,
    pub ilvl: LevelIndex,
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
    pub numbering: Option<Numbering>,
    pub jc: Option<Jc>,
    pub spacing: Option<Spacing>,
    pub ind: Option<Ind>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow_control: Option<bool>,
    pub bidi: Option<bool>,
    pub outline_lvl: Option<Number<0, 9>>,
    pub p_bdr: Option<PBdr>,
    pub shd: Option<Shd>,
    /// At least one stop.
    pub tabs: Option<Vec<TabStop>>,
}

/// One border line (`w:bdr` of a run, a side of `w:pBdr`). The omitted `sz`, `space` and `color` are written as 0, 0 and `auto`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Bdr {
    pub val: BorderStyle,
    /// Eighth-points.
    pub sz: Option<Number<0, 96>>,
    /// Points.
    pub space: Option<Number<0, 31>>,
    pub color: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct PBdr {
    pub top: Option<Bdr>,
    pub left: Option<Bdr>,
    pub bottom: Option<Bdr>,
    pub right: Option<Bdr>,
    pub between: Option<Bdr>,
}

/// `w:shd`; the omitted `val`, `color` and `fill` are written as `clear`, `auto` and `auto`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Shd {
    pub val: Option<ShadingType>,
    pub color: Option<String>,
    pub fill: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct TabStop {
    pub val: TabType,
    pub pos: SignedTwips,
    pub leader: Option<LeaderType>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Lang {
    pub val: Option<String>,
    #[serde(rename = "eastAsia")]
    pub east_asia: Option<String>,
    pub bidi: Option<String>,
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

pub enum Inline {
    Run(Box<Run>),
    Break(Break),
    Tab(Tab),
    Hyperlink(Hyperlink),
    Bookmark(Bookmark),
    Field(Box<Field>),
    Image(Image),
    FootnoteRef(NoteRef),
    EndnoteRef(NoteRef),
}

/// Exactly one of `url` (external) and `anchor` (a bookmark). One run only in this unit:
/// `ooxml-docx` writes a hyperlink around the text of a single run.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Hyperlink {
    pub url: Option<String>,
    pub anchor: Option<String>,
    pub inlines: Vec<Inline>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Bookmark {
    pub name: String,
    pub inlines: Vec<Inline>,
}

/// `field` is `pageRef` (needs `bookmark`, may have `hyperlink`) or `seq` (needs `identifier`), written dirty
/// (ADR-0038 §1b); or `page`, `numPages` or `sectionPages` (no other key but `rPr`), written with a cached 1.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Field {
    pub field: String,
    pub bookmark: Option<String>,
    pub hyperlink: Option<bool>,
    pub identifier: Option<String>,
    pub r_pr: Option<RPr>,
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
        let (kind, value) = tagged(Value::deserialize(d)?, &["paragraph", "toc", "table"])?;
        if kind == "toc" { return decode(value).map(Block::Toc); }
        if kind == "table" { return decode(value).map(Block::Table); }
        decode(value).map(|p| Block::Paragraph(Box::new(p)))
    }
}

impl<'de> Deserialize<'de> for Inline {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let (kind, value) = tagged(Value::deserialize(d)?, &["run", "break", "tab", "hyperlink", "bookmark", "field", "image", "footnoteRef", "endnoteRef"])?;
        match kind.as_str() {
            "run" => decode(value).map(|r| Inline::Run(Box::new(r))),
            "break" => decode(value).map(Inline::Break),
            "hyperlink" => decode(value).map(Inline::Hyperlink),
            "bookmark" => decode(value).map(Inline::Bookmark),
            "field" => decode(value).map(Inline::Field),
            "image" => decode(value).map(Inline::Image),
            "footnoteRef" => decode(value).map(Inline::FootnoteRef),
            "endnoteRef" => decode(value).map(Inline::EndnoteRef),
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
    enum BlockSchema { Paragraph(Box<Paragraph>), Toc(Box<Toc>), Table(Box<Table>) }

    #[derive(JsonSchema)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    #[allow(dead_code)]
    enum InlineSchema { Run(Box<Run>), Break(Break), Tab(Tab), Hyperlink(Hyperlink), Bookmark(Bookmark), Field(Box<Field>), Image(Image), FootnoteRef(NoteRef), EndnoteRef(NoteRef) }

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
    #[serde(rename = "bCs")]
    pub b_cs: Option<bool>,
    pub i: Option<bool>,
    #[serde(rename = "iCs")]
    pub i_cs: Option<bool>,
    pub strike: Option<bool>,
    pub u: Option<Underline>,
    /// Six hex digits, or `auto`.
    pub color: Option<String>,
    /// Half-points.
    pub sz: Option<Number<1, 3_276>>,
    pub font: Option<Font>,
    pub highlight: Option<Highlight>,
    pub caps: Option<bool>,
    #[serde(rename = "smallCaps")]
    pub small_caps: Option<bool>,
    pub dstrike: Option<bool>,
    /// Character spacing, twips.
    pub spacing: Option<SignedTwips>,
    /// Half-points.
    pub kern: Option<Number<1, 3_276>>,
    pub lang: Option<Lang>,
    pub bdr: Option<Bdr>,
    pub shd: Option<Shd>,
    /// Half-points.
    #[serde(rename = "szCs")]
    pub sz_cs: Option<Number<1, 3_276>>,
    #[serde(rename = "vertAlign")]
    pub vert_align: Option<VertAlign>,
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
const LATER_FIELDS: &[&str] = &["border"];
const LATER_KINDS: &[&str] = &[];

/// Fields whose value must be a JSON string. Derived enum decoders would also
/// take `{"left": null}`.
const STRING_FIELDS: &[&str] = &[
    "fmt", "jc", "orient", "type", "u", "highlight", "lineRule", "color", "kind", "val", "leader", "vertAlign", "fill", "tabLeader", "layout", "alignment", "vAlign", "vMerge", "rule", "style", "name", "description", "title",
];
/// The only arrays of the wire format; derived struct decoders would otherwise take positional ones.
const ARRAY_FIELDS: &[&str] = &[
    "abstractNums", "nums", "levels", "startOverrides", "sections", "blocks", "inlines", "tabs", "add", "replace", "remove",
    "cachedEntries", "stylesWithLevels", "rows", "cells", "columnWidths", "media", "children", "footnotes", "endnotes",
];

/// Later-unit fields and kinds anywhere in the plan, before any shape check
/// (a `footnotes: []` is unsupported, not a misplaced array).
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
            if !ARRAY_FIELDS.contains(&last) && path.rsplit('/').nth(1) != Some("startOverrides") {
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

fn bdr(b: &Bdr, path: &str) -> Result<docx::Border> {
    Ok(docx::Border {
        style: b.val.docx(),
        size: b.sz.map_or(0, |n| n.0 as u8),
        space: b.space.map_or(0, |n| n.0 as u32),
        color: b.color.as_deref().map_or(Ok(docx::Color::Auto), |c| color(c, &format!("{path}/color")))?,
    })
}

fn shd(s: &Shd, path: &str) -> Result<docx::Shading> {
    let paint = |c: &Option<String>, key: &str| c.as_deref().map_or(Ok(docx::Color::Auto), |c| color(c, &format!("{path}/{key}")));
    Ok(docx::Shading {
        pattern: s.val.map_or(docx::ShadingPattern::Clear, ShadingType::docx),
        color: paint(&s.color, "color")?,
        fill: paint(&s.fill, "fill")?,
    })
}

/// A language tag: non-empty, ASCII letters, digits and hyphens.
fn lang_tag(tag: &Option<String>, path: &str) -> Result<docx::Prop<String>> {
    match tag {
        Some(t) if t.is_empty() || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
            Err(invalid(path, "expected a language tag of letters, digits and hyphens"))
        }
        other => Ok(prop(other.clone())),
    }
}

impl RPr {
    pub fn format(&self, path: &str) -> Result<docx::RunFormat> {
        let lang = match &self.lang {
            None => docx::Prop::Keep,
            Some(l) if l.val.is_none() && l.east_asia.is_none() && l.bidi.is_none() => {
                return Err(invalid(&format!("{path}/lang"), "expected at least one of val, eastAsia and bidi"));
            }
            Some(l) => {
                let tag = |t: &Option<String>, key: &str| match lang_tag(t, &format!("{path}/lang/{key}"))? {
                    docx::Prop::Set(v) => Ok(Some(v)),
                    _ => Ok::<_, BuildError>(None),
                };
                docx::Prop::Set(docx::Lang { val: tag(&l.val, "val")?, east_asia: tag(&l.east_asia, "eastAsia")?, bidi: tag(&l.bidi, "bidi")? })
            }
        };
        let font = |slot: &Option<String>| prop(slot.clone());
        let fonts = self.font.as_ref().map(|f| docx::FontSlots {
            ascii: font(&f.ascii), h_ansi: font(&f.h_ansi), east_asia: font(&f.east_asia), cs: font(&f.cs),
        });
        Ok(docx::RunFormat {
            bold: prop(self.b),
            italic: prop(self.i),
            bold_cs: prop(self.b_cs),
            italic_cs: prop(self.i_cs),
            strike: prop(self.strike),
            underline: prop(self.u.map(Underline::docx)),
            color: prop(self.color.as_deref().map(|c| color(c, &format!("{path}/color"))).transpose()?),
            size: prop(self.sz.and_then(|n| docx::HalfPoints::new(n.0 as u16))),
            highlight: prop(self.highlight.map(Highlight::docx)),
            fonts: fonts.unwrap_or_default(),
            caps: prop(self.caps),
            small_caps: prop(self.small_caps),
            double_strike: prop(self.dstrike),
            char_spacing: prop(self.spacing.map(|n| n.0 as i32)),
            kern: prop(self.kern.and_then(|n| docx::HalfPoints::new(n.0 as u16))),
            lang,
            border: prop(self.bdr.as_ref().map(|b| bdr(b, &format!("{path}/bdr"))).transpose()?),
            shading: prop(self.shd.as_ref().map(|s| shd(s, &format!("{path}/shd"))).transpose()?),
            size_cs: prop(self.sz_cs.and_then(|n| docx::HalfPoints::new(n.0 as u16))),
            vert_align: prop(self.vert_align.map(VertAlign::docx)),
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
        f.widow_control = prop(self.widow_control);
        f.bidi = prop(self.bidi);
        f.outline_level = prop(self.outline_lvl.map(|n| n.0 as u8));
        f.shading = prop(self.shd.as_ref().map(|s| shd(s, &format!("{path}/shd"))).transpose()?);
        if let Some(b) = &self.p_bdr {
            let side = |side: &Option<Bdr>, key: &str| side.as_ref().map(|s| bdr(s, &format!("{path}/pBdr/{key}"))).transpose();
            let borders = docx::ParagraphBorders {
                top: side(&b.top, "top")?, left: side(&b.left, "left")?, bottom: side(&b.bottom, "bottom")?,
                right: side(&b.right, "right")?, between: side(&b.between, "between")?, bar: None,
            };
            if borders == docx::ParagraphBorders::default() {
                return Err(invalid(&format!("{path}/pBdr"), "expected at least one side"));
            }
            f.borders = docx::Prop::Set(borders);
        }
        if let Some(stops) = &self.tabs {
            if stops.is_empty() {
                return Err(invalid(&format!("{path}/tabs"), "expected at least one tab stop"));
            }
            f.tabs = docx::Prop::Set(stops.iter().map(|t| docx::TabStop { kind: t.val.docx(), position: t.pos.0 as i32, leader: t.leader.map(LeaderType::docx) }).collect());
        }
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

/// One piece of a paragraph that needs the one-by-one path (hyperlinks, fields, bookmarks).
pub enum Item {
    Run(docx::NewRun, String),
    /// A hyperlink around one run; `format` is the run's `rPr`, if any.
    Hyperlink { path: String, text: String, target: docx::HyperlinkTarget, format: Option<docx::RunFormat> },
    Field { path: String, spec: docx::FieldSpec },
    /// A page, numPages or sectionPages field with the run format of its `rPr`.
    Page { path: String, spec: docx::FieldSpec, format: docx::RunFormat },
    /// A bookmark starts here; it is added when its `Close` comes, over the text between.
    Open { path: String, name: String },
    Close,
    /// An image at the end of the paragraph so far; `path` is the inline's.
    Image { path: String, image: Image },
    /// A note reference at the end of the paragraph so far; the note is the plan's `key` of that kind.
    NoteRef { path: String, endnote: bool, key: String },
}

fn plain_run(inline: &Inline, at: &str) -> Result<docx::NewRun> {
    Ok(match inline {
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
        _ => unreachable!("plain_run takes runs, breaks and tabs"),
    })
}

fn flatten(inlines: &[Inline], path: &str, names: &mut std::collections::HashSet<String>, out: &mut Vec<Item>) -> Result<()> {
    for (i, inline) in inlines.iter().enumerate() {
        let at = format!("{path}/inlines/{i}");
        match inline {
            Inline::Run(_) | Inline::Break(_) | Inline::Tab(_) => out.push(Item::Run(plain_run(inline, &at)?, at)),
            Inline::Hyperlink(h) => {
                let target = match (&h.url, &h.anchor) {
                    (Some(url), None) => docx::HyperlinkTarget::External(url.clone()),
                    (None, Some(anchor)) => docx::HyperlinkTarget::Bookmark(anchor.clone()),
                    _ => return Err(invalid(&at, "expected exactly one of url and anchor")),
                };
                let [Inline::Run(run)] = h.inlines.as_slice() else {
                    return Err(error("UnsupportedInUnit", &format!("{at}/inlines"), "a hyperlink holds exactly one run in this unit"));
                };
                plain_run(&h.inlines[0], &format!("{at}/inlines/0"))?;
                let format = run.r_pr.as_ref().map(|r| r.format(&format!("{at}/inlines/0/rPr"))).transpose()?;
                out.push(Item::Hyperlink { path: at, text: run.text.clone(), target, format });
            }
            Inline::Bookmark(b) => {
                // Word compares bookmark names ignoring case.
                if !names.insert(b.name.to_lowercase()) {
                    return Err(error("BookmarkExists", &format!("{at}/name"), format!("bookmark {:?} is already defined", b.name)));
                }
                out.push(Item::Open { path: at.clone(), name: b.name.clone() });
                flatten(&b.inlines, &at, names, out)?;
                out.push(Item::Close);
            }
            Inline::Image(image) => out.push(Item::Image { path: at, image: image.clone() }),
            Inline::FootnoteRef(r) | Inline::EndnoteRef(r) => {
                out.push(Item::NoteRef { path: at, endnote: matches!(inline, Inline::EndnoteRef(_)), key: r.key.clone() });
            }
            Inline::Field(f) => {
                if let "page" | "numPages" | "sectionPages" = f.field.as_str() {
                    if f.bookmark.is_some() || f.hyperlink.is_some() || f.identifier.is_some() {
                        return Err(invalid(&at, "page fields take only rPr"));
                    }
                    let spec = match f.field.as_str() {
                        "page" => docx::FieldSpec::Page,
                        "numPages" => docx::FieldSpec::NumPages,
                        _ => docx::FieldSpec::SectionPages,
                    };
                    let format = f.r_pr.as_ref().map(|r| r.format(&format!("{at}/rPr"))).transpose()?.unwrap_or_default();
                    out.push(Item::Page { path: at, spec, format });
                    continue;
                }
                if f.r_pr.is_some() {
                    return Err(error("UnsupportedInUnit", &format!("{at}/rPr"), "rPr on pageRef and seq"));
                }
                let spec = match (f.field.as_str(), &f.bookmark, &f.identifier) {
                    ("pageRef", Some(bookmark), None) => docx::FieldSpec::PageRef { bookmark: bookmark.clone(), hyperlink: f.hyperlink.unwrap_or(false) },
                    ("seq", None, Some(identifier)) if f.hyperlink.is_none() => docx::FieldSpec::Seq { identifier: identifier.clone() },
                    ("pageRef" | "seq", ..) => return Err(invalid(&at, "pageRef takes bookmark and hyperlink, seq takes identifier")),
                    _ => return Err(invalid(&format!("{at}/field"), "expected pageRef, seq, page, numPages or sectionPages")),
                };
                out.push(Item::Field { path: at, spec });
            }
        }
    }
    Ok(())
}

impl Paragraph {
    /// The paragraph, and `Some(items)` when it has a hyperlink, field or bookmark (then `runs` is
    /// empty and the items are applied one by one, in order).
    pub fn new_paragraph(&self, path: &str, names: &mut std::collections::HashSet<String>) -> Result<(docx::NewParagraph, Option<Vec<Item>>)> {
        let mut items = Vec::with_capacity(self.inlines.len());
        flatten(&self.inlines, path, names, &mut items)?;
        let format = self.p_pr.as_ref().map(|p| p.format(&format!("{path}/pPr"))).transpose()?;
        let mut paragraph = docx::NewParagraph { style: self.style.clone(), format: format.unwrap_or_default(), runs: Vec::new(), list: None };
        if let Some(Item::Page { path, .. }) = items.iter().find(|i| matches!(i, Item::Page { .. }))
            && items.iter().any(|i| matches!(i, Item::Hyperlink { .. } | Item::Field { .. }))
        {
            // Page fields are written from anchor runs placed by run index; a deferred link, pageRef or seq adds runs later.
            return Err(error("UnsupportedInUnit", path, "a page field in a paragraph with a hyperlink, pageRef or seq"));
        }
        if items.iter().all(|i| matches!(i, Item::Run(..))) {
            paragraph.runs = items.into_iter().map(|i| match i { Item::Run(r, _) => r, _ => unreachable!() }).collect();
            return Ok((paragraph, None));
        }
        Ok((paragraph, Some(items)))
    }
}

impl Section {
    pub fn format(&self, path: &str) -> Result<docx::SectionFormat> {
        let mut f = docx::SectionFormat {
            kind: prop(self.kind.map(SectionType::docx)),
            title_page: prop(self.title_page),
            ..Default::default()
        };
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
        if let Some(n) = &self.page_numbers {
            f.page_numbering.start = prop(n.start.map(|v| v.0 as u32));
            f.page_numbering.format = prop(n.fmt.map(LevelFormat::docx));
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
