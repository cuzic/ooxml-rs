//! Direct formatting (ADR-0007 §4) and style references (§5's setters).
//!
//! Every setter plans its writes over the read model, dry-runs every
//! insertion against the unchanged tree, checks that every new `w:`
//! attribute has a prefixed WML binding in scope (review n4), and only then
//! writes. For parents with alternate content, the dry run uses the same
//! rank-based placement as the write (ADR-0020 U3).

use core::fmt::NumBuffer;
use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ChildOf, Content, ElementSpec, LensMut, QName, RawItem, RawNode};
use ooxml_schema::wml::{
    self, SectionProperties,
    Bold, BoldComplexScript, Color as ColorEl, FontSize, FontSizeComplexScript, Highlight as HighlightEl,
    Indentation, Italic, ItalicComplexScript, Justification, KeepLines, KeepNext, NS_W, Paragraph as P,
    ParagraphProperties, ParagraphStyleId, Run as R, RunFonts, RunProperties, RunStyle, SpacingBetweenLines, Strike,
    Underline as UnderlineEl, VerticalTextAlignment,
};

use crate::RunContext;
use crate::body::Wrapper;
use crate::document::{Document, node_at};
use crate::error::{Error, Result};
use crate::fields::Operation;
use crate::names::{RPR_CHANGE, is};
use crate::story::{ParaRef, RunRef};

/// A property value to write: keep what is there, set it, or remove the
/// element so that the value is inherited again (ADR-0007 §4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Prop<T> {
    /// Leave it as it is (the default).
    #[default]
    Keep,
    /// Write this value.
    Set(T),
    /// Remove the direct value.
    Clear,
}

/// `w:color/@w:val`.
///
/// `#[non_exhaustive]`: `Hex` was added later. Equality compares the representation, so
/// `Hex(ff0000)`, `Hex(FF0000)` and `Rgb(255, 0, 0)` are all unequal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Color {
    /// `auto`.
    Auto,
    /// `RRGGBB`.
    Rgb(u8, u8, u8),
    /// Six ASCII hex digits, case kept as given. Only [`Color::hex`] creates one.
    Hex(HexColor),
}

/// Six validated ASCII hex digits. The field is private, so a value cannot hold anything else:
///
/// ```compile_fail
/// let _ = ooxml_docx::HexColor([b'G'; 6]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HexColor([u8; 6]);

impl HexColor {
    /// The digits as written.
    pub fn as_str(&self) -> &str {
        // Only ASCII hex digits are stored (see `Color::hex`).
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl Color {
    /// `RRGGBB` text written as given (no upper-casing); `None` unless six ASCII hex digits.
    pub fn hex(s: &str) -> Option<Self> {
        let b: [u8; 6] = s.as_bytes().try_into().ok()?;
        b.iter().all(u8::is_ascii_hexdigit).then_some(Color::Hex(HexColor(b)))
    }

    fn lexical(self) -> String {
        match self {
            Color::Auto => "auto".into(),
            Color::Rgb(r, g, b) => format!("{r:02X}{g:02X}{b:02X}"),
            Color::Hex(h) => h.as_str().into(),
        }
    }
}

/// A font size in half-points, 1..=3276 (Word's 1638 pt limit *(u)*).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HalfPoints(u16);

impl HalfPoints {
    /// `None` outside 1..=3276.
    pub fn new(half_points: u16) -> Option<Self> {
        (1..=3276).contains(&half_points).then_some(HalfPoints(half_points))
    }

    /// The value.
    pub fn get(self) -> u16 {
        self.0
    }
}

macro_rules! lexical_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $name { $($(#[$vm])* $v),* }
        impl $name {
            /// The value as written in the file.
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$v => $s),* }
            }
        }
    };
}

pub(crate) use lexical_enum;

lexical_enum!(
    /// `ST_Border` line styles (excluding art borders).
    BorderStyle {
        /// `nil`
        Nil = "nil",
        /// `none`
        None = "none",
        /// `single`
        Single = "single",
        /// `thick`
        Thick = "thick",
        /// `double`
        Double = "double",
        /// `dotted`
        Dotted = "dotted",
        /// `dashed`
        Dashed = "dashed",
        /// `dotDash`
        DotDash = "dotDash",
        /// `dotDotDash`
        DotDotDash = "dotDotDash",
        /// `triple`
        Triple = "triple",
        /// `thinThickSmallGap`
        ThinThickSmallGap = "thinThickSmallGap",
        /// `thickThinSmallGap`
        ThickThinSmallGap = "thickThinSmallGap",
        /// `thinThickThinSmallGap`
        ThinThickThinSmallGap = "thinThickThinSmallGap",
        /// `thinThickMediumGap`
        ThinThickMediumGap = "thinThickMediumGap",
        /// `thickThinMediumGap`
        ThickThinMediumGap = "thickThinMediumGap",
        /// `thinThickThinMediumGap`
        ThinThickThinMediumGap = "thinThickThinMediumGap",
        /// `thinThickLargeGap`
        ThinThickLargeGap = "thinThickLargeGap",
        /// `thickThinLargeGap`
        ThickThinLargeGap = "thickThinLargeGap",
        /// `thinThickThinLargeGap`
        ThinThickThinLargeGap = "thinThickThinLargeGap",
        /// `wave`
        Wave = "wave",
        /// `doubleWave`
        DoubleWave = "doubleWave",
        /// `dashSmallGap`
        DashSmallGap = "dashSmallGap",
        /// `dashDotStroked`
        DashDotStroked = "dashDotStroked",
        /// `threeDEmboss`
        ThreeDEmboss = "threeDEmboss",
        /// `threeDEngrave`
        ThreeDEngrave = "threeDEngrave",
        /// `outset`
        Outset = "outset",
        /// `inset`
        Inset = "inset",
    }
);

lexical_enum!(
    /// `ST_Shd`.
    ShadingPattern {
        /// `nil`
        Nil = "nil",
        /// `clear`
        Clear = "clear",
        /// `solid`
        Solid = "solid",
        /// `horzStripe`
        HorzStripe = "horzStripe",
        /// `vertStripe`
        VertStripe = "vertStripe",
        /// `reverseDiagStripe`
        ReverseDiagStripe = "reverseDiagStripe",
        /// `diagStripe`
        DiagStripe = "diagStripe",
        /// `horzCross`
        HorzCross = "horzCross",
        /// `diagCross`
        DiagCross = "diagCross",
        /// `thinHorzStripe`
        ThinHorzStripe = "thinHorzStripe",
        /// `thinVertStripe`
        ThinVertStripe = "thinVertStripe",
        /// `thinReverseDiagStripe`
        ThinReverseDiagStripe = "thinReverseDiagStripe",
        /// `thinDiagStripe`
        ThinDiagStripe = "thinDiagStripe",
        /// `thinHorzCross`
        ThinHorzCross = "thinHorzCross",
        /// `thinDiagCross`
        ThinDiagCross = "thinDiagCross",
        /// `pct5`
        Pct5 = "pct5",
        /// `pct10`
        Pct10 = "pct10",
        /// `pct12`
        Pct12 = "pct12",
        /// `pct15`
        Pct15 = "pct15",
        /// `pct20`
        Pct20 = "pct20",
        /// `pct25`
        Pct25 = "pct25",
        /// `pct30`
        Pct30 = "pct30",
        /// `pct35`
        Pct35 = "pct35",
        /// `pct37`
        Pct37 = "pct37",
        /// `pct40`
        Pct40 = "pct40",
        /// `pct45`
        Pct45 = "pct45",
        /// `pct50`
        Pct50 = "pct50",
        /// `pct55`
        Pct55 = "pct55",
        /// `pct60`
        Pct60 = "pct60",
        /// `pct62`
        Pct62 = "pct62",
        /// `pct65`
        Pct65 = "pct65",
        /// `pct70`
        Pct70 = "pct70",
        /// `pct75`
        Pct75 = "pct75",
        /// `pct80`
        Pct80 = "pct80",
        /// `pct85`
        Pct85 = "pct85",
        /// `pct87`
        Pct87 = "pct87",
        /// `pct90`
        Pct90 = "pct90",
        /// `pct95`
        Pct95 = "pct95",
    }
);

lexical_enum!(
    /// `ST_TabJc`.
    TabKind {
        /// `clear`
        Clear = "clear",
        /// `start`
        Start = "start",
        /// `center`
        Center = "center",
        /// `end`
        End = "end",
        /// `decimal`
        Decimal = "decimal",
        /// `bar`
        Bar = "bar",
        /// `num`
        Num = "num",
        /// `left`
        Left = "left",
        /// `right`
        Right = "right",
    }
);

lexical_enum!(
    /// `ST_TabTlc`.
    TabLeader {
        /// `none`
        None = "none",
        /// `dot`
        Dot = "dot",
        /// `hyphen`
        Hyphen = "hyphen",
        /// `underscore`
        Underscore = "underscore",
        /// `heavy`
        Heavy = "heavy",
        /// `middleDot`
        MiddleDot = "middleDot",
    }
);

/// A line border (CT_Border).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Border {
    /// `w:val`
    pub style: BorderStyle,
    /// eighth-points
    pub size: u8,
    /// points
    pub space: u32,
    /// `w:color`
    pub color: Color,
}

/// Foreground pattern and background fill (CT_Shd).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shading {
    /// `w:val`
    pub pattern: ShadingPattern,
    /// `w:color`
    pub color: Color,
    /// `w:fill`
    pub fill: Color,
}

/// One paragraph tab stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabStop {
    /// `w:val`
    pub kind: TabKind,
    /// twips
    pub position: i32,
    /// `w:leader`
    pub leader: Option<TabLeader>,
}

/// Paragraph borders in schema order.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct ParagraphBorders {
    /// `w:top`
    pub top: Option<Border>,
    /// `w:left`
    pub left: Option<Border>,
    /// `w:bottom`
    pub bottom: Option<Border>,
    /// `w:right`
    pub right: Option<Border>,
    /// `w:between`
    pub between: Option<Border>,
    /// `w:bar`
    pub bar: Option<Border>,
}

/// Language tags for the three script groups.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Lang {
    /// `w:val`
    pub val: Option<String>,
    /// `w:eastAsia`
    pub east_asia: Option<String>,
    /// `w:bidi`
    pub bidi: Option<String>,
}

lexical_enum!(
    /// `ST_Underline`.
    Underline {
        /// `single`
        Single = "single", /// `words`
        Words = "words", /// `double`
        Double = "double", /// `thick`
        Thick = "thick", /// `dotted`
        Dotted = "dotted", /// `dottedHeavy`
        DottedHeavy = "dottedHeavy", /// `dash`
        Dash = "dash", /// `dashedHeavy`
        DashedHeavy = "dashedHeavy", /// `dashLong`
        DashLong = "dashLong", /// `dashLongHeavy`
        DashLongHeavy = "dashLongHeavy", /// `dotDash`
        DotDash = "dotDash", /// `dashDotHeavy`
        DashDotHeavy = "dashDotHeavy", /// `dotDotDash`
        DotDotDash = "dotDotDash", /// `dashDotDotHeavy`
        DashDotDotHeavy = "dashDotDotHeavy", /// `wave`
        Wave = "wave", /// `wavyHeavy`
        WavyHeavy = "wavyHeavy", /// `wavyDouble`
        WavyDouble = "wavyDouble", /// `none`
        None = "none",
    }
);

lexical_enum!(
    /// `ST_HighlightColor` (17 values).
    Highlight {
        /// `black`
        Black = "black", /// `blue`
        Blue = "blue", /// `cyan`
        Cyan = "cyan", /// `green`
        Green = "green", /// `magenta`
        Magenta = "magenta", /// `red`
        Red = "red", /// `yellow`
        Yellow = "yellow", /// `white`
        White = "white", /// `darkBlue`
        DarkBlue = "darkBlue", /// `darkCyan`
        DarkCyan = "darkCyan", /// `darkGreen`
        DarkGreen = "darkGreen", /// `darkMagenta`
        DarkMagenta = "darkMagenta", /// `darkRed`
        DarkRed = "darkRed", /// `darkYellow`
        DarkYellow = "darkYellow", /// `darkGray`
        DarkGray = "darkGray", /// `lightGray`
        LightGray = "lightGray", /// `none`
        None = "none",
    }
);

lexical_enum!(
    /// `w:vertAlign` values.
    VertAlign {
        /// `baseline`
        Baseline = "baseline", /// `superscript`
        Superscript = "superscript", /// `subscript`
        Subscript = "subscript",
    }
);

lexical_enum!(
    /// `w:jc` values Phase1 writes: `left`/`right`, not `start`/`end` (ADR-0007 §4, Q9).
    Alignment {
        /// `left`
        Left = "left", /// `center`
        Center = "center", /// `right`
        Right = "right", /// `both` (justified)
        Both = "both", /// `distribute`
        Distribute = "distribute",
    }
);

/// The four font slots of `w:rFonts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontSlots<T> {
    /// `w:ascii`
    pub ascii: T,
    /// `w:hAnsi`
    pub h_ansi: T,
    /// `w:eastAsia`
    pub east_asia: T,
    /// `w:cs`
    pub cs: T,
}

/// Line spacing (`w:spacing/@w:line` + `@w:lineRule`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineSpacing {
    /// `auto`, in 240ths of a line (240 = single).
    Auto(u32),
    /// `exact`, in twips.
    Exact(u32),
    /// `atLeast`, in twips.
    AtLeast(u32),
}

/// First-line indentation (`w:ind/@w:firstLine` or `@w:hanging`), twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FirstLine {
    /// `w:firstLine`
    Indent(u32),
    /// `w:hanging`
    Hanging(u32),
}

/// Run properties to write (ADR-0007 §4). `Default` keeps everything; build
/// one with struct update syntax (`RunFormat { bold: Prop::Set(true),
/// ..RunFormat::default() }`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunFormat {
    /// `w:caps`
    pub caps: Prop<bool>,
    /// `w:smallCaps`
    pub small_caps: Prop<bool>,
    /// `w:dstrike`
    pub double_strike: Prop<bool>,
    /// `w:spacing` in twips
    pub char_spacing: Prop<i32>,
    /// `w:kern`
    pub kern: Prop<HalfPoints>,
    /// `w:lang`
    pub lang: Prop<Lang>,
    /// `w:bdr`
    pub border: Prop<Border>,
    /// `w:shd`
    pub shading: Prop<Shading>,
    /// `w:b`
    pub bold: Prop<bool>,
    /// `w:bCs`
    pub bold_cs: Prop<bool>,
    /// `w:i`
    pub italic: Prop<bool>,
    /// `w:iCs`
    pub italic_cs: Prop<bool>,
    /// `w:strike`
    pub strike: Prop<bool>,
    /// `w:u/@w:val` (the underline colour attributes are kept)
    pub underline: Prop<Underline>,
    /// `w:color/@w:val`; setting it removes `w:themeColor`, `w:themeTint`, `w:themeShade`
    pub color: Prop<Color>,
    /// `w:sz`
    pub size: Prop<HalfPoints>,
    /// `w:szCs`
    pub size_cs: Prop<HalfPoints>,
    /// `w:highlight`
    pub highlight: Prop<Highlight>,
    /// `w:vertAlign`
    pub vert_align: Prop<VertAlign>,
    /// `w:rFonts` slots; setting one removes that slot's theme attribute (`w:asciiTheme`, …, `w:cstheme`)
    pub fonts: FontSlots<Prop<String>>,
}

/// Paragraph properties to write (ADR-0007 §4). `Default` keeps everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParagraphFormat {
    /// `w:pageBreakBefore`
    pub page_break_before: Prop<bool>,
    /// `w:widowControl`
    pub widow_control: Prop<bool>,
    /// `w:bidi`
    pub bidi: Prop<bool>,
    /// `w:outlineLvl`
    pub outline_level: Prop<u8>,
    /// `w:pBdr` (replace all sides)
    pub borders: Prop<ParagraphBorders>,
    /// `w:shd`
    pub shading: Prop<Shading>,
    /// `w:tabs` (replace all stops, at least one)
    pub tabs: Prop<Vec<TabStop>>,
    /// `w:jc`
    pub alignment: Prop<Alignment>,
    /// `w:spacing/@w:before`, twips
    pub space_before: Prop<u32>,
    /// `w:spacing/@w:after`, twips
    pub space_after: Prop<u32>,
    /// `w:spacing/@w:line` + `@w:lineRule`
    pub line_spacing: Prop<LineSpacing>,
    /// `w:ind/@w:left`, twips
    pub indent_left: Prop<i32>,
    /// `w:ind/@w:right`, twips
    pub indent_right: Prop<i32>,
    /// `w:ind/@w:firstLine` or `@w:hanging`
    pub first_line: Prop<FirstLine>,
    /// `w:keepNext`
    pub keep_next: Prop<bool>,
    /// `w:keepLines`
    pub keep_lines: Prop<bool>,
}

// ---------------------------------------------------------------------
// Plans
// ---------------------------------------------------------------------

/// Which property element (dispatches to its generated type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Caps,
    SmallCaps,
    DoubleStrike,
    CharSpacing,
    Kern,
    Languages,
    Border,
    Shading,
    PageBreakBefore,
    WidowControl,
    BiDi,
    OutlineLevel,
    ParagraphBorders,
    Tabs,
    RStyle,
    RFonts,
    B,
    BCs,
    I,
    ICs,
    Strike,
    Color,
    Sz,
    SzCs,
    Highlight,
    U,
    VertAlign,
    PStyle,
    KeepNext,
    KeepLines,
    Spacing,
    Ind,
    Jc,
    SectType,
    Cols,
    PgNumType,
    PgSz,
    PgMar,
    TitlePg,
}

impl Kind {
    fn qname(self) -> QName {
        match self {
            Kind::Caps => wml::Caps::QNAME,
            Kind::SmallCaps => wml::SmallCaps::QNAME,
            Kind::DoubleStrike => wml::DoubleStrike::QNAME,
            Kind::CharSpacing => wml::Spacing::QNAME,
            Kind::Kern => wml::Kern::QNAME,
            Kind::Languages => wml::Languages::QNAME,
            Kind::Border => wml::Border::QNAME,
            Kind::Shading => wml::Shading::QNAME,
            Kind::PageBreakBefore => wml::PageBreakBefore::QNAME,
            Kind::WidowControl => wml::WidowControl::QNAME,
            Kind::BiDi => wml::BiDi::QNAME,
            Kind::OutlineLevel => wml::OutlineLevel::QNAME,
            Kind::ParagraphBorders => wml::ParagraphBorders::QNAME,
            Kind::Tabs => wml::Tabs::QNAME,
            Kind::RStyle => RunStyle::QNAME,
            Kind::RFonts => RunFonts::QNAME,
            Kind::B => Bold::QNAME,
            Kind::BCs => BoldComplexScript::QNAME,
            Kind::I => Italic::QNAME,
            Kind::ICs => ItalicComplexScript::QNAME,
            Kind::Strike => Strike::QNAME,
            Kind::Color => ColorEl::QNAME,
            Kind::Sz => FontSize::QNAME,
            Kind::SzCs => FontSizeComplexScript::QNAME,
            Kind::Highlight => HighlightEl::QNAME,
            Kind::U => UnderlineEl::QNAME,
            Kind::VertAlign => VerticalTextAlignment::QNAME,
            Kind::PStyle => ParagraphStyleId::QNAME,
            Kind::KeepNext => KeepNext::QNAME,
            Kind::KeepLines => KeepLines::QNAME,
            Kind::Spacing => SpacingBetweenLines::QNAME,
            Kind::Ind => Indentation::QNAME,
            Kind::Jc => Justification::QNAME,
            Kind::SectType => wml::SectionType::QNAME,
            Kind::Cols => wml::Columns::QNAME,
            Kind::PgNumType => wml::PageNumberType::QNAME,
            Kind::PgSz => wml::PageSize::QNAME,
            Kind::PgMar => wml::PageMargin::QNAME,
            Kind::TitlePg => wml::TitlePage::QNAME,
        }
    }
}

const fn w(local: &'static str) -> QName {
    QName::new(NS_W, local)
}
const VAL: QName = w("val");

type Attributes = Vec<(QName, String)>;

pub(crate) fn shading_attrs(shd: Shading) -> Attributes {
    vec![
        (VAL, shd.pattern.as_str().into()),
        (w("color"), shd.color.lexical()),
        (w("fill"), shd.fill.lexical()),
    ]
}

pub(crate) fn border_attrs(b: Border) -> Attributes {
    vec![
        (VAL, b.style.as_str().into()),
        (w("sz"), b.size.format_into(&mut NumBuffer::new()).into()),
        (w("space"), b.space.format_into(&mut NumBuffer::new()).into()),
        (w("color"), b.color.lexical()),
    ]
}

#[derive(Clone, Debug)]
struct PropertyChild {
    name: QName,
    attrs: Attributes,
}

// Compare according to the property type. In particular, w:val can also
// be an opaque string (e.g. a style id or a language tag).
fn matches_attr(kind: Kind, node: &RawNode, q: QName, want: &str) -> bool {
    let Some(actual) = node.attr(q) else { return false };
    if actual == want {
        return true;
    }
    match (kind, q.local) {
        (Kind::PgNumType, "start") | (Kind::Cols, "num" | "space" | "w")
        | (Kind::CharSpacing | Kind::Kern | Kind::OutlineLevel, "val")
        | (Kind::Border | Kind::ParagraphBorders, "sz" | "space")
        | (Kind::Tabs, "pos") => actual.trim().parse::<i64>().is_ok_and(|n| Ok(n) == want.parse()),
        (Kind::Border | Kind::ParagraphBorders | Kind::Shading, "color")
        | (Kind::Shading, "fill") => {
            // ST_HexColorRGB is hexBinary. Only XML whitespace may surround the digits.
            want.len() == 6 && ooxml_core::value::trim_xml_ws(actual).eq_ignore_ascii_case(want)
        }
        _ => false,
    }
}

fn is_format_trivia(item: &RawItem) -> bool {
    match item {
        RawItem::Markup(_) => true,
        RawItem::Text(t) => t.is_whitespace() && !t.is_cdata(),
        RawItem::Element(_) => false,
    }
}

impl PropertyChild {
    fn matches(&self, kind: Kind, e: &RawNode) -> bool {
        e.is(self.name) && e.children().iter().all(is_format_trivia)
            && e.attrs().iter().filter(|a| !a.name().is_namespace_declaration()).count() == self.attrs.len()
            && self.attrs.iter().all(|(q, v)| matches_attr(kind, e, *q, v))
    }

    fn insert<E: ElementSpec, C: ChildOf<E>>(&self, parent: &mut LensMut<'_, E>) -> Result<()> {
        let mut child = parent.insert::<C>()?;
        for (q, value) in &self.attrs {
            child.set_attr(*q, value)?;
        }
        Ok(())
    }
}

/// The planned change of one property element.
#[derive(Clone, Debug)]
pub(crate) struct PropPlan {
    children: Option<Vec<PropertyChild>>,
    pub kind: Kind,
    /// Item index of the existing element in its container.
    pub existing: Option<usize>,
    pub remove_element: bool,
    pub set: Vec<(QName, String)>,
    pub remove: Vec<QName>,
}

/// Planned changes of one container (`w:rPr` of a run, `w:pPr` of a paragraph).
#[derive(Clone, Debug, Default)]
pub(crate) struct ContainerPlan {
    pub props: Vec<PropPlan>,
}

impl ContainerPlan {
    pub(crate) fn has_nested_children(&self) -> bool {
        self.props.iter().any(|op| op.children.as_ref().is_some_and(|c| !c.is_empty()))
    }

    /// Does the plan only remove (elements or attributes)? Only then can it
    /// leave its container empty, and the empty container be removed.
    pub(crate) fn removes_only(&self) -> bool {
        self.props.iter().all(|p| p.remove_element || (p.set.is_empty() && !p.remove.is_empty()))
    }
}

/// Skips indentation and line breaks without discarding raw XML content.
fn has_only_layout_whitespace(node: &RawNode) -> bool {
    node.children().iter().all(|child| {
        matches!(child, RawItem::Text(text) if !text.is_cdata() && text.is_whitespace())
    })
}

fn is_empty_container(node: &RawNode) -> bool {
    node.attrs().iter().all(|attr| attr.name().is_namespace_declaration())
        && has_only_layout_whitespace(node)
}

/// Builds `PropPlan`s against an existing container (or none).
pub(crate) struct Planner<'a> {
    container: Option<&'a RawNode>,
    pub plan: ContainerPlan,
}

fn reads_on(e: &RawNode) -> Option<bool> {
    match e.attr(VAL) {
        None => Some(true),
        Some(v) => ooxml_core::value::parse_on_off(v),
    }
}

/// A branch can supply the requested direct child without exposing it in
/// the parent's direct child list. Only nested compatibility wrappers
/// preserve this relationship to the parent.
fn branch_supplies(parent: &RawNode, qname: QName) -> bool {
    parent.elements().filter(|e| e.is(MC_ALTERNATE_CONTENT)).any(|ac| {
        ac.elements().any(|branch| {
            branch.elements().any(|child| child.is(qname)) || branch_supplies(branch, qname)
        })
    })
}

impl<'a> Planner<'a> {
    pub(crate) fn new(container: Option<&'a RawNode>) -> Self {
        Planner { container, plan: ContainerPlan::default() }
    }

    /// The single existing element of `kind`, if its siblings can be resolved.
    fn existing(&self, kind: Kind) -> Result<Option<(usize, &'a RawNode)>> {
        let Some(c) = self.container else { return Ok(None) };
        let q = kind.qname();
        let mut found = c.indexed_elements().filter(|(_, e)| e.is(q));
        let first = found.next();
        // U3 permits a new sibling, while retaining the existing direct
        // property edit guard and refusing properties supplied by a branch.
        if branch_supplies(c, q) || (first.is_some() && c.elements().any(|e| e.is(MC_ALTERNATE_CONTENT))) {
            let parent = if c.is(RunProperties::QNAME) {
                RunProperties::QNAME
            } else if c.is(SectionProperties::QNAME) {
                SectionProperties::QNAME
            } else {
                ParagraphProperties::QNAME
            };
            return Err(Error::Core(ooxml_core::Error::UnresolvedSibling(parent)));
        }
        if found.next().is_some() {
            return Err(Error::DuplicateProperty { name: format!("w:{}", q.local) });
        }
        Ok(first)
    }

    fn push(&mut self, kind: Kind, existing: Option<(usize, &RawNode)>, set: Vec<(QName, String)>, remove: Vec<QName>) {
        // drop no-op sets and removals of absent attributes
        let set: Vec<(QName, String)> = set
            .into_iter()
            .filter(|(q, v)| existing.is_none_or(|(_, e)| !matches_attr(kind, e, *q, v)))
            .collect();
        let remove: Vec<QName> =
            remove.into_iter().filter(|q| existing.is_some_and(|(_, e)| e.attr(*q).is_some())).collect();
        if set.is_empty() && remove.is_empty() && !(kind == Kind::Languages && existing.is_none()) {
            return;
        }
        self.plan.props.push(PropPlan { children: None, kind, existing: existing.map(|(i, _)| i), remove_element: false, set, remove });
    }

    fn replace_children(&mut self, kind: Kind, children: Vec<PropertyChild>) -> Result<()> {
        self.replace_property(kind, vec![], children)
    }

    pub(crate) fn columns(&mut self, attrs: Attributes, widths: Vec<Attributes>) -> Result<()> {
        let children = widths.into_iter().map(|attrs| PropertyChild { name: wml::Column::QNAME, attrs }).collect();
        self.replace_property(Kind::Cols, attrs, children)
    }

    fn replace_property(&mut self, kind: Kind, set: Attributes, children: Vec<PropertyChild>) -> Result<()> {
        let existing = self.existing(kind)?;
        if let Some((_, node)) = existing {
            let mut desired = children.iter();
            let same = node.children().iter().all(|item| match item {
                RawItem::Element(e) => desired.next().is_some_and(|child| child.matches(kind, e)),
                other => is_format_trivia(other),
            });
            if same && desired.next().is_none()
                && (kind != Kind::Cols || (
                    node.attrs().iter().filter(|a| !a.name().is_namespace_declaration()).count() == set.len()
                    && set.iter().all(|(q, v)| matches_attr(kind, node, *q, v))
                ))
            {
                return Ok(());
            }
        }
        self.plan.props.push(PropPlan {
            kind, existing: existing.map(|(i, _)| i), children: Some(children),
            remove_element: false, set, remove: vec![],
        });
        Ok(())
    }

    fn shading(&mut self, prop: &Prop<Shading>) -> Result<()> {
        match prop {
            Prop::Keep => {}
            Prop::Clear => self.clear(Kind::Shading)?,
            Prop::Set(shd) => {
                let attrs = shading_attrs(*shd);
                self.push(Kind::Shading, self.existing(Kind::Shading)?, attrs, vec![
                    w("themeColor"), w("themeTint"), w("themeShade"),
                    w("themeFill"), w("themeFillTint"), w("themeFillShade"),
                ]);
            }
        }
        Ok(())
    }

    pub(crate) fn clear(&mut self, kind: Kind) -> Result<()> {
        if let Some((i, _)) = self.existing(kind)? {
            self.plan.props.push(PropPlan { children: None, kind, existing: Some(i), remove_element: true, set: vec![], remove: vec![] });
        }
        Ok(())
    }

    pub(crate) fn on_off(&mut self, kind: Kind, prop: &Prop<bool>) -> Result<()> {
        match prop {
            Prop::Keep => Ok(()),
            Prop::Clear => self.clear(kind),
            Prop::Set(v) => {
                let ex = self.existing(kind)?;
                if ex.is_some_and(|(_, e)| reads_on(e) == Some(*v)) {
                    return Ok(());
                }
                let (set, remove) = if *v { (vec![], vec![VAL]) } else { (vec![(VAL, "0".to_owned())], vec![]) };
                match ex {
                    // `<w:b/>` for true: a new element needs no attribute
                    None if *v => {
                        self.plan.props.push(PropPlan { children: None, kind, existing: None, remove_element: false, set, remove: vec![] });
                    }
                    _ => self.push(kind, ex, set, remove),
                }
                Ok(())
            }
        }
    }

    /// An element whose only written attribute is `w:val`.
    pub(crate) fn val(&mut self, kind: Kind, prop: Prop<String>, remove: &[&'static str]) -> Result<()> {
        match prop {
            Prop::Keep => Ok(()),
            Prop::Clear => self.clear(kind),
            Prop::Set(v) => {
                let ex = self.existing(kind)?;
                self.push(kind, ex, vec![(VAL, v)], remove.iter().map(|l| w(l)).collect());
                Ok(())
            }
        }
    }

    /// Attribute-level writes into one element (`w:rFonts`, `w:spacing`,
    /// `w:ind`). An element left with no attribute and no child by removals
    /// is removed.
    pub(crate) fn attrs(&mut self, kind: Kind, set: Vec<(QName, String)>, remove: Vec<QName>) -> Result<()> {
        if set.is_empty() && remove.is_empty() {
            return Ok(());
        }
        let ex = self.existing(kind)?;
        if set.is_empty()
            && let Some((i, e)) = ex
        {
            let left = e.attrs().iter().filter(|a| !a.name().is_namespace_declaration()).filter(|a| !remove.iter().any(|q| a.name().is(*q))).count();
            if left == 0 && has_only_layout_whitespace(e) && remove.iter().any(|q| e.attr(*q).is_some()) {
                self.plan.props.push(PropPlan { children: None, kind, existing: Some(i), remove_element: true, set: vec![], remove: vec![] });
                return Ok(());
            }
        }
        self.push(kind, ex, set, remove);
        Ok(())
    }
}

fn lexical<T: Copy>(p: &Prop<T>, s: impl Fn(T) -> &'static str) -> Prop<String> {
    match p {
        Prop::Keep => Prop::Keep,
        Prop::Clear => Prop::Clear,
        Prop::Set(v) => Prop::Set(s(*v).to_owned()),
    }
}

fn numeric<T: Copy + Into<i64>>(prop: &Prop<T>) -> Prop<String> {
    match *prop {
        Prop::Keep => Prop::Keep,
        Prop::Clear => Prop::Clear,
        Prop::Set(v) => Prop::Set(v.into().format_into(&mut NumBuffer::new()).into()),
    }
}

/// Plans a [`RunFormat`] against a run's `w:rPr` (or none).
pub(crate) fn plan_run(rpr: Option<&RawNode>, f: &RunFormat) -> Result<ContainerPlan> {
    let mut pl = Planner::new(rpr);
    pl.on_off(Kind::Caps, &f.caps)?;
    pl.on_off(Kind::SmallCaps, &f.small_caps)?;
    pl.on_off(Kind::DoubleStrike, &f.double_strike)?;
    pl.val(Kind::CharSpacing, numeric(&f.char_spacing), &[])?;
    pl.shading(&f.shading)?;
    match &f.lang {
        Prop::Keep => {}
        Prop::Clear => pl.clear(Kind::Languages)?,
        Prop::Set(lang) => {
            let mut set = Vec::new();
            let mut remove = Vec::new();
            for (q, tag) in [(VAL, &lang.val), (w("eastAsia"), &lang.east_asia), (w("bidi"), &lang.bidi)] {
                if let Some(tag) = tag {
                    if let Some((_, ch)) = ooxml_core::value::first_invalid_xml_char(tag) {
                        return Err(Error::InvalidXmlChar { ch });
                    }
                    set.push((q, tag.clone()));
                } else {
                    remove.push(q);
                }
            }
            pl.push(Kind::Languages, pl.existing(Kind::Languages)?, set, remove);
        }
    }
    match f.border {
        Prop::Keep => {}
        Prop::Clear => pl.clear(Kind::Border)?,
        Prop::Set(b) => pl.push(Kind::Border, pl.existing(Kind::Border)?, border_attrs(b),
            vec![w("themeColor"), w("themeTint"), w("themeShade"), w("shadow"), w("frame")]),
    }
    pl.on_off(Kind::B, &f.bold)?;
    pl.on_off(Kind::BCs, &f.bold_cs)?;
    pl.on_off(Kind::I, &f.italic)?;
    pl.on_off(Kind::ICs, &f.italic_cs)?;
    pl.on_off(Kind::Strike, &f.strike)?;
    pl.val(Kind::U, lexical(&f.underline, |u| u.as_str()), &[])?;
    // colour: an equal value is a no-op only when no theme attribute supersedes it
    if let Prop::Set(c) = f.color {
        let ex = pl.existing(Kind::Color)?;
        let want = c.lexical();
        let same = ex.is_some_and(|(_, e)| e.attr(VAL).is_some_and(|v| v.eq_ignore_ascii_case(&want)));
        let theme = ["themeColor", "themeTint", "themeShade"];
        if !same || ex.is_some_and(|(_, e)| theme.iter().any(|t| e.attr(w(t)).is_some())) {
            let set = if same { vec![] } else { vec![(VAL, want)] };
            pl.push(Kind::Color, ex, set, theme.iter().map(|t| w(t)).collect());
        }
    } else if f.color == Prop::Clear {
        pl.clear(Kind::Color)?;
    }
    for (kind, p) in [(Kind::Kern, &f.kern), (Kind::Sz, &f.size), (Kind::SzCs, &f.size_cs)] {
        let v = match p {
            Prop::Set(h) => {
                let ex = pl.existing(kind)?;
                // numeric comparison: `24` and `24.0` are not both integers, so raw equality is used after trimming
                let mut buf = NumBuffer::new();
                let value = h.get().format_into(&mut buf);
                if ex.is_some_and(|(_, e)| e.attr(VAL).map(str::trim) == Some(value)) {
                    continue;
                }
                Prop::Set(value.into())
            }
            Prop::Clear => Prop::Clear,
            Prop::Keep => Prop::Keep,
        };
        pl.val(kind, v, &[])?;
    }
    pl.val(Kind::Highlight, lexical(&f.highlight, |h| h.as_str()), &[])?;
    pl.val(Kind::VertAlign, lexical(&f.vert_align, |v| v.as_str()), &[])?;
    // fonts: one element, attribute-level
    let mut set = Vec::new();
    let mut remove = Vec::new();
    for (p, slot, theme) in [
        (&f.fonts.ascii, "ascii", "asciiTheme"),
        (&f.fonts.h_ansi, "hAnsi", "hAnsiTheme"),
        (&f.fonts.east_asia, "eastAsia", "eastAsiaTheme"),
        (&f.fonts.cs, "cs", "cstheme"),
    ] {
        match p {
            Prop::Keep => {}
            Prop::Set(name) => {
                if name.is_empty() {
                    return Err(Error::InvalidValue { what: "font name", value: String::new() });
                }
                // at plan time, so that nothing is written (review of PR #59, M2)
                if let Some((_, ch)) = ooxml_core::value::first_invalid_xml_char(name) {
                    return Err(Error::InvalidXmlChar { ch });
                }
                set.push((w(slot), name.clone()));
                remove.push(w(theme));
            }
            Prop::Clear => {
                remove.push(w(slot));
                remove.push(w(theme));
            }
        }
    }
    pl.attrs(Kind::RFonts, set, remove)?;
    Ok(pl.plan)
}

/// Inherited superseding attributes found on a paragraph's style chain
/// (ADR-0007 §4, review m3): `(element local name, attribute local name)` →
/// the resolved value, most specific level first.
pub(crate) type Inherited<'a> = &'a dyn Fn(&'static str, &'static str) -> Result<Option<String>>;

fn active(v: &Option<String>, autospacing: bool) -> bool {
    match v {
        None => false,
        Some(v) if autospacing => ooxml_core::value::parse_on_off(v) != Some(false),
        Some(v) => v.trim().parse::<i64>().ok().is_none_or(|n| n != 0),
    }
}

/// Plans a [`ParagraphFormat`] against a paragraph's `w:pPr` (or none).
pub(crate) fn plan_paragraph(ppr: Option<&RawNode>, f: &ParagraphFormat, inherited: Inherited<'_>) -> Result<ContainerPlan> {
    let mut pl = Planner::new(ppr);
    pl.on_off(Kind::PageBreakBefore, &f.page_break_before)?;
    pl.on_off(Kind::WidowControl, &f.widow_control)?;
    pl.on_off(Kind::BiDi, &f.bidi)?;
    pl.val(Kind::OutlineLevel, numeric(&f.outline_level), &[])?;
    pl.shading(&f.shading)?;
    match &f.borders {
        Prop::Keep => {}
        Prop::Clear => pl.clear(Kind::ParagraphBorders)?,
        Prop::Set(b) => {
            let mut sides = Vec::new();
            for (name, side) in [
                (wml::TopBorder::QNAME, b.top), (wml::LeftBorder::QNAME, b.left),
                (wml::BottomBorder::QNAME, b.bottom), (wml::RightBorder::QNAME, b.right),
                (wml::BetweenBorder::QNAME, b.between), (wml::BarBorder::QNAME, b.bar),
            ] {
                if let Some(border) = side {
                    sides.push(PropertyChild { name, attrs: border_attrs(border) });
                }
            }
            pl.replace_children(Kind::ParagraphBorders, sides)?;
        }
    }
    match &f.tabs {
        Prop::Keep => {}
        Prop::Clear => pl.clear(Kind::Tabs)?,
        Prop::Set(stops) => {
            if stops.is_empty() {
                return Err(Error::InvalidValue { what: "tabs", value: "[]".into() });
            }
            let children = stops.iter().map(|stop| {
                let mut attrs = vec![(VAL, stop.kind.as_str().into()),
                    (w("pos"), stop.position.format_into(&mut NumBuffer::new()).into())];
                if let Some(leader) = stop.leader {
                    attrs.push((w("leader"), leader.as_str().into()));
                }
                PropertyChild { name: wml::TabStop::QNAME, attrs }
            }).collect();
            pl.replace_children(Kind::Tabs, children)?;
        }
    }
    pl.on_off(Kind::KeepNext, &f.keep_next)?;
    pl.on_off(Kind::KeepLines, &f.keep_lines)?;
    // spacing
    let mut set = Vec::new();
    let mut remove = Vec::new();
    // `superseding`: (attribute, is an on/off autospacing flag)
    let supersede = |set: &mut Vec<(QName, String)>, remove: &mut Vec<QName>, el: &'static str, attrs: &[(&'static str, bool)]| -> Result<()> {
        for &(a, flag) in attrs {
            if active(&inherited(el, a)?, flag) {
                set.push((w(a), "0".into()));
            } else {
                remove.push(w(a));
            }
        }
        Ok(())
    };
    for (p, attr, sup) in [
        (&f.space_before, "before", [("beforeLines", false), ("beforeAutospacing", true)]),
        (&f.space_after, "after", [("afterLines", false), ("afterAutospacing", true)]),
    ] {
        match p {
            Prop::Keep => {}
            Prop::Set(t) => {
                set.push((w(attr), t.to_string()));
                supersede(&mut set, &mut remove, "spacing", &sup)?;
            }
            // Clear returns to the inherited value: the superseding attributes go too
            // (review of PR #59, m2), as a font slot's Clear removes its theme attribute
            Prop::Clear => {
                remove.push(w(attr));
                remove.extend(sup.iter().map(|(a, _)| w(a)));
            }
        }
    }
    match f.line_spacing {
        Prop::Keep => {}
        Prop::Set(l) => {
            let (v, rule) = match l {
                LineSpacing::Auto(v) => (v, "auto"),
                LineSpacing::Exact(v) => (v, "exact"),
                LineSpacing::AtLeast(v) => (v, "atLeast"),
            };
            set.push((w("line"), v.to_string()));
            let rule_absent = ppr
                .and_then(|p| p.elements().find(|e| e.is(SpacingBetweenLines::QNAME)))
                .is_some_and(|sp| sp.attr(w("lineRule")).is_none());
            // `auto` is lineRule's default: an element without it already reads as auto
            // (review of PR #59, n2)
            if !(rule == "auto" && rule_absent) {
                set.push((w("lineRule"), rule.into()));
            }
        }
        Prop::Clear => remove.extend([w("line"), w("lineRule")]),
    }
    pl.attrs(Kind::Spacing, set, remove)?;
    // indentation
    let mut set = Vec::new();
    let mut remove = Vec::new();
    for (p, attr, plain, chars) in [
        (&f.indent_left, "left", "start", [("leftChars", false), ("startChars", false)]),
        (&f.indent_right, "right", "end", [("rightChars", false), ("endChars", false)]),
    ] {
        match p {
            Prop::Keep => {}
            Prop::Set(t) => {
                set.push((w(attr), t.to_string()));
                remove.push(w(plain));
                supersede(&mut set, &mut remove, "ind", &chars)?;
            }
            Prop::Clear => {
                remove.extend([w(attr), w(plain)]);
                remove.extend(chars.iter().map(|(a, _)| w(a)));
            }
        }
    }
    match f.first_line {
        Prop::Keep => {}
        Prop::Set(fl) => {
            let (attr, other, v) = match fl {
                FirstLine::Indent(v) => ("firstLine", "hanging", v),
                FirstLine::Hanging(v) => ("hanging", "firstLine", v),
            };
            set.push((w(attr), v.to_string()));
            remove.push(w(other));
            supersede(&mut set, &mut remove, "ind", &[("firstLineChars", false), ("hangingChars", false)])?;
        }
        Prop::Clear => remove.extend([w("firstLine"), w("hanging"), w("firstLineChars"), w("hangingChars")]),
    }
    pl.attrs(Kind::Ind, set, remove)?;
    match f.alignment {
        Prop::Keep => {}
        Prop::Set(a) => pl.val(Kind::Jc, Prop::Set(a.as_str().into()), &[])?,
        Prop::Clear => pl.clear(Kind::Jc)?,
    }
    Ok(pl.plan)
}

// ---------------------------------------------------------------------
// Dry run and write
// ---------------------------------------------------------------------

/// Item index where `insert::<C>()` would put a new child `q` of a parent
/// with content `E`: before the first child of a later slot.
pub(crate) fn slot_index<E: ElementSpec>(parent: &RawNode, q: QName) -> usize {
    let Content::Slots(slots) = E::CONTENT else { return parent.children().len() };
    let Some(slot) = slots.iter().position(|s| s.contains(q)) else { return parent.children().len() };
    parent
        .indexed_elements()
        .find(|(_, c)| slots.iter().position(|s| s.names.iter().any(|n| c.is(*n))).is_some_and(|r| r > slot))
        .map_or(parent.children().len(), |(i, _)| i)
}

/// Is the WML namespace bound to a non-empty prefix in scope at the element
/// at `path` (from `root`), declarations on `extra` (a new child) included?
/// `set_attr` needs one for a new `w:` attribute (review n4).
pub(crate) fn wml_prefix_in_scope(root: &RawNode, path: &[usize]) -> bool {
    prefix_in_scope(root, path, NS_W)
}

/// Is `uri` bound to a non-empty prefix in scope at the element at `path`?
pub(crate) fn prefix_in_scope(root: &RawNode, path: &[usize], uri: &str) -> bool {
    let mut decls: Vec<(Option<String>, String)> = Vec::new();
    let mut node = root;
    let push = |n: &RawNode, decls: &mut Vec<(Option<String>, String)>| {
        for a in n.attrs().iter().filter(|a| a.name().is_namespace_declaration()) {
            decls.push((a.name().declared_prefix().map(str::to_owned), a.value().to_owned()));
        }
    };
    push(node, &mut decls);
    for &i in path {
        node = node.children()[i].as_element().expect("paths point at elements");
        push(node, &mut decls);
    }
    let effective = |p: &str| decls.iter().rev().find(|(q, _)| q.as_deref() == Some(p)).map(|(_, u)| u.as_str());
    decls.iter().any(|(p, u)| u == uri && p.as_deref().is_some_and(|p| !p.is_empty() && effective(p) == Some(uri)))
}

macro_rules! dispatch {
    ($kind:expr, $f:ident $args:tt; $($k:ident => $t:ty),* $(,)?) => {
        match $kind { $(Kind::$k => $f::<_, $t> $args,)* _ => unreachable!("kind not in this container") }
    };
}

fn check_one<E: ElementSpec, C: ChildOf<E>>(parent: &LensMut<'_, E>, idx: usize) -> ooxml_core::Result<()> {
    if parent.node().elements().any(|e| e.is(MC_ALTERNATE_CONTENT)) {
        return parent.check_insert::<C>();
    }
    parent.check_insert_at::<C>(idx)
}

fn check_new_container_child<E: ElementSpec>(parent: &LensMut<'_, E>, limit: usize) -> ooxml_core::Result<()> {
    // The root counts as one level, followed by the path, the container,
    // and its property child. The new container has no source position.
    if parent.path().len() + 3 > limit {
        return Err(ooxml_core::Error::TooDeep { limit, position: 0 });
    }
    Ok(())
}

fn apply_one<E: ElementSpec, C: ChildOf<E>>(parent: &mut LensMut<'_, E>, op: &PropPlan) -> Result<()> {
    if op.remove_element {
        parent.remove::<C>();
        return Ok(());
    }
    let mut c = parent.get_or_insert::<C>()?;
    for q in &op.remove {
        c.remove_attr(*q)?;
    }
    for (q, v) in &op.set {
        c.set_attr(*q, v)?;
    }
    Ok(())
}

fn check_rpr(rpr: &LensMut<'_, RunProperties>, op: &PropPlan) -> ooxml_core::Result<()> {
    let idx = slot_index::<RunProperties>(rpr.node(), op.kind.qname());
    dispatch!(op.kind, check_one (rpr, idx);
        Caps => wml::Caps,
        SmallCaps => wml::SmallCaps,
        DoubleStrike => wml::DoubleStrike,
        CharSpacing => wml::Spacing,
        Kern => wml::Kern,
        Languages => wml::Languages,
        Border => wml::Border,
        Shading => wml::Shading,
        RStyle => RunStyle, RFonts => RunFonts, B => Bold, BCs => BoldComplexScript, I => Italic,
        ICs => ItalicComplexScript, Strike => Strike, Color => ColorEl, Sz => FontSize,
        SzCs => FontSizeComplexScript, Highlight => HighlightEl, U => UnderlineEl, VertAlign => VerticalTextAlignment)
}

pub(crate) fn apply_rpr(rpr: &mut LensMut<'_, RunProperties>, op: &PropPlan) -> Result<()> {
    dispatch!(op.kind, apply_one (rpr, op);
        Caps => wml::Caps,
        SmallCaps => wml::SmallCaps,
        DoubleStrike => wml::DoubleStrike,
        CharSpacing => wml::Spacing,
        Kern => wml::Kern,
        Languages => wml::Languages,
        Border => wml::Border,
        Shading => wml::Shading,
        RStyle => RunStyle, RFonts => RunFonts, B => Bold, BCs => BoldComplexScript, I => Italic,
        ICs => ItalicComplexScript, Strike => Strike, Color => ColorEl, Sz => FontSize,
        SzCs => FontSizeComplexScript, Highlight => HighlightEl, U => UnderlineEl, VertAlign => VerticalTextAlignment)
}

pub(crate) fn apply_section(sect: &mut LensMut<'_, SectionProperties>, plan: &ContainerPlan) -> Result<()> {
    for op in plan.props.iter().filter(|op| op.existing.is_none()) {
        let idx = slot_index::<SectionProperties>(sect.node(), op.kind.qname());
        dispatch!(op.kind, check_one (sect, idx);
            Cols => wml::Columns, PgNumType => wml::PageNumberType,
            SectType => wml::SectionType, PgSz => wml::PageSize, PgMar => wml::PageMargin, TitlePg => wml::TitlePage)?;
    }
    for op in &plan.props {
        if let Some(children) = &op.children {
            sect.remove::<wml::Columns>();
            let mut cols = sect.insert::<wml::Columns>()?;
            for (q, v) in &op.set {
                cols.set_attr(*q, v)?;
            }
            for child in children {
                child.insert::<_, wml::Column>(&mut cols)?;
            }
            continue;
        }
        dispatch!(op.kind, apply_one (sect, op);
            Cols => wml::Columns, PgNumType => wml::PageNumberType,
            SectType => wml::SectionType, PgSz => wml::PageSize, PgMar => wml::PageMargin, TitlePg => wml::TitlePage)?;
    }
    Ok(())
}

fn check_ppr(ppr: &LensMut<'_, ParagraphProperties>, op: &PropPlan) -> ooxml_core::Result<()> {
    let idx = slot_index::<ParagraphProperties>(ppr.node(), op.kind.qname());
    dispatch!(op.kind, check_one (ppr, idx);
        PageBreakBefore => wml::PageBreakBefore,
        WidowControl => wml::WidowControl,
        BiDi => wml::BiDi,
        OutlineLevel => wml::OutlineLevel,
        ParagraphBorders => wml::ParagraphBorders,
        Shading => wml::Shading,
        Tabs => wml::Tabs,
        PStyle => ParagraphStyleId, KeepNext => KeepNext, KeepLines => KeepLines, Spacing => SpacingBetweenLines,
        Ind => Indentation, Jc => Justification)
}

pub(crate) fn apply_ppr(ppr: &mut LensMut<'_, ParagraphProperties>, op: &PropPlan) -> Result<()> {
    if let Some(children) = &op.children {
        match op.kind {
            Kind::Tabs => {
                let mut tabs = ppr.get_or_insert::<wml::Tabs>()?;
                tabs.remove_range(0..tabs.node().children().len());
                for child in children {
                    child.insert::<_, wml::TabStop>(&mut tabs)?;
                }
            }
            Kind::ParagraphBorders => {
                let mut borders = ppr.get_or_insert::<wml::ParagraphBorders>()?;
                borders.remove_range(0..borders.node().children().len());
                for child in children {
                    match child.name {
                        wml::TopBorder::QNAME => child.insert::<_, wml::TopBorder>(&mut borders)?,
                        wml::LeftBorder::QNAME => child.insert::<_, wml::LeftBorder>(&mut borders)?,
                        wml::BottomBorder::QNAME => child.insert::<_, wml::BottomBorder>(&mut borders)?,
                        wml::RightBorder::QNAME => child.insert::<_, wml::RightBorder>(&mut borders)?,
                        wml::BetweenBorder::QNAME => child.insert::<_, wml::BetweenBorder>(&mut borders)?,
                        wml::BarBorder::QNAME => child.insert::<_, wml::BarBorder>(&mut borders)?,
                        _ => unreachable!("unknown border side"),
                    }
                }
            }
            _ => unreachable!("only tabs and borders have children"),
        }
        return Ok(());
    }
    dispatch!(op.kind, apply_one (ppr, op);
        PageBreakBefore => wml::PageBreakBefore,
        WidowControl => wml::WidowControl,
        BiDi => wml::BiDi,
        OutlineLevel => wml::OutlineLevel,
        ParagraphBorders => wml::ParagraphBorders,
        Shading => wml::Shading,
        Tabs => wml::Tabs,
        PStyle => ParagraphStyleId, KeepNext => KeepNext, KeepLines => KeepLines, Spacing => SpacingBetweenLines,
        Ind => Indentation, Jc => Justification)
}

/// Does any planned write add a `w:` attribute that is not there yet (so
/// `set_attr` will need a prefixed WML binding)?
fn adds_attribute(container: Option<&RawNode>, op: &PropPlan) -> bool {
    let el = op.existing.and_then(|i| container?.children().get(i)?.as_element());
    op.children.as_ref().is_some_and(|c| !c.is_empty()) || op.set.iter().any(|(q, _)| el.is_none_or(|e| e.attr(*q).is_none()))
}

impl Document {
    /// R1, R2 (incl. a tracked formatting change on the run) and R3 for a
    /// run to format (ADR-0007 §4 "Targets"; R4 is not required).
    pub(crate) fn check_formattable_run(&self, at: RunRef) -> Result<()> {
        let r = self.run_at(at).ok_or(Error::NoSuchRun { paragraph: at.para.index, run: at.run })?;
        match r.check_settable() {
            Err(Error::InsideRevision { context: RunContext::Direct }) if r.has_formatting_change() => {
                return Err(Error::TrackedPropertyChange { element: "w:rPrChange" });
            }
            Ok(()) | Err(Error::RunNotTextOnly { .. }) => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// ADR-0007 §4 "Targets" for a paragraph.
    pub(crate) fn check_formattable_paragraph(&self, at: ParaRef) -> Result<()> {
        let p = self.paragraph_at(at).ok_or(Error::NoSuchParagraph(at.index))?;
        if let Some(w) = self.stories[at.story.0].index.wrappers(p.info.frame).into_iter().find(|w| *w != Wrapper::Hyperlink) {
            return Err(Error::UnsupportedContext { ancestor: w.qname() });
        }
        if p.runs().any(|r| r.in_field()) {
            return Err(Error::InsideField);
        }
        if let Some(ppr) = p.raw().elements().find(|e| is::<ParagraphProperties>(e)) {
            if ppr.elements().any(|e| e.is(w("pPrChange"))) {
                return Err(Error::TrackedPropertyChange { element: "w:pPrChange" });
            }
            let mark = ppr.elements().find(|e| e.is(w("rPr")));
            for (local, context) in [
                ("ins", RunContext::Inserted),
                ("del", RunContext::Deleted),
                ("moveFrom", RunContext::MovedFrom),
                ("moveTo", RunContext::MovedTo),
            ] {
                if mark.is_some_and(|m| m.elements().any(|e| e.is(w(local)))) {
                    return Err(Error::InsideRevision { context });
                }
            }
            if mark.is_some_and(|m| m.elements().any(|e| e.is(RPR_CHANGE))) {
                return Err(Error::TrackedPropertyChange { element: "w:rPrChange" });
            }
        }
        if p.info.in_revision_range {
            return Err(Error::InsideRevision { context: RunContext::Direct });
        }
        let path = self.stories[at.story.0].index.path(p.info.frame);
        crate::revisions::check_path(self.story_root_node(at.story), &path)?;
        Ok(())
    }

    /// The run's `w:rPr`, its path from the story root, and the run's path.
    pub(crate) fn run_container(&self, at: RunRef) -> Result<(Option<&RawNode>, Vec<usize>)> {
        let missing = || Error::NoSuchRun { paragraph: at.para.index, run: at.run };
        let data = self.stories.get(at.para.story.0).ok_or(Error::NoSuchStory)?;
        let info = data.index.paragraphs.get(at.para.index).and_then(|p| p.runs.get(at.run)).ok_or_else(missing)?;
        let path = data.index.path(info.frame);
        let r = node_at(self.story_root_node(at.para.story), &path);
        if branch_supplies(r, RunProperties::QNAME) {
            return Err(Error::Core(ooxml_core::Error::UnresolvedSibling(R::QNAME)));
        }
        Ok((r.elements().find(|e| is::<RunProperties>(e)), path))
    }

    pub(crate) fn para_container(&self, at: ParaRef) -> Result<(Option<&RawNode>, Vec<usize>)> {
        let data = self.stories.get(at.story.0).ok_or(Error::NoSuchStory)?;
        let info = data.index.paragraphs.get(at.index).ok_or(Error::NoSuchParagraph(at.index))?;
        let path = data.index.path(info.frame);
        let p = node_at(self.story_root_node(at.story), &path);
        if branch_supplies(p, ParagraphProperties::QNAME) {
            return Err(Error::Core(ooxml_core::Error::UnresolvedSibling(P::QNAME)));
        }
        Ok((p.elements().find(|e| is::<ParagraphProperties>(e)), path))
    }

    /// n4: every new `w:` attribute will find a prefixed WML binding.
    pub(crate) fn check_prefixes(&self, story: crate::story::StoryIndex, path: &[usize], container: Option<&RawNode>, plan: &ContainerPlan) -> Result<()> {
        let root = self.story_root_node(story);
        let parent = node_at(root, path);
        let cpath: Vec<usize> = match container {
            Some(c) => {
                let i = parent.children().iter().position(|x| x.as_element().is_some_and(|e| std::ptr::eq(e, c))).expect("child");
                path.iter().copied().chain([i]).collect()
            }
            None => path.to_vec(),
        };
        for op in plan.props.iter().filter(|op| adds_attribute(container, op)) {
            let p: Vec<usize> = match op.existing {
                Some(i) => cpath.iter().copied().chain([i]).collect(),
                None => cpath.clone(),
            };
            if !wml_prefix_in_scope(root, &p) {
                return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
            }
        }
        Ok(())
    }

    /// Plans, dry-runs and writes run formatting on several runs atomically.
    fn format_runs(&mut self, runs: &[RunRef], f: &RunFormat) -> Result<()> {
        self.write_gate_for(Operation::Format)?;
        let mut plans = Vec::new();
        for &at in runs {
            self.check_formattable_run(at)?;
            let (rpr, path) = self.run_container(at)?;
            let plan = plan_run(rpr, f)?;
            if plan.props.is_empty() {
                continue;
            }
            self.check_prefixes(at.para.story, &path, rpr, &plan)?;
            plans.push((at, plan));
        }
        self.write_run_plans(plans)
    }

    pub(crate) fn write_run_plans(&mut self, plans: Vec<(RunRef, ContainerPlan)>) -> Result<()> {
        let max_depth = self.pkg.parse_options().max_depth;
        for (at, plan) in &plans {
            self.with_run(*at, |r| {
                match r.child_mut::<RunProperties>() {
                    Some(rpr) => {
                        for op in &plan.props {
                            if op.existing.is_none() && !op.remove_element {
                                check_rpr(&rpr, op)?;
                            }
                        }
                    }
                    None => {
                        let idx = slot_index::<R>(r.node(), RunProperties::QNAME);
                        check_one::<R, RunProperties>(r, idx)?;
                        check_new_container_child(r, max_depth)?;
                    }
                }
                Ok(())
            })?;
        }
        let mut touched = std::collections::BTreeSet::new();
        for (at, plan) in &plans {
            self.with_run(*at, |r| {
                let emptied = {
                    let mut rpr = r.get_or_insert::<RunProperties>()?;
                    for op in &plan.props {
                        apply_rpr(&mut rpr, op)?;
                    }
                    plan.removes_only() && is_empty_container(rpr.node())
                };
                // a container a Clear left empty goes too (review of PR #59, n1)
                if emptied {
                    r.remove::<RunProperties>();
                }
                Ok(())
            })?;
            touched.insert(at.para);
        }
        for p in touched {
            self.bump(p);
            self.reindex(p.story);
        }
        Ok(())
    }

    /// Writes direct run properties (ADR-0007 §4) on one run. Writing a value
    /// the run already has is a no-op (byte-identical output); setting a
    /// property removes the attributes that would override it (theme colour
    /// and font attributes).
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Format`]); R1–R3 of the run ([`Error::InsideField`],
    /// [`Error::InsideRevision`], [`Error::UnsupportedContext`]),
    /// [`Error::TrackedPropertyChange`]; [`Error::DuplicateProperty`];
    /// `Core(UnresolvedSibling)` (producer order or `mc:AlternateContent`)
    /// and other dry-run failures; `Core(NamespaceNotInScope)` when the part
    /// binds WML only as the default namespace; [`Error::InvalidValue`].
    pub fn format_run(&mut self, run: RunRef, f: &RunFormat) -> Result<()> {
        self.format_runs(&[run], f)
    }

    /// [`Self::format_run`] on every run of the paragraph, atomically.
    pub fn format_paragraph_runs(&mut self, p: ParaRef, f: &RunFormat) -> Result<()> {
        let para = self.paragraph_at(p).ok_or(Error::NoSuchParagraph(p.index))?;
        let runs: Vec<RunRef> = para.runs().map(|r| r.run_ref()).collect();
        self.format_runs(&runs, f)
    }

    /// Writes direct paragraph properties (ADR-0007 §4). Setting an indent or
    /// spacing value removes the direct attributes that supersede it
    /// (`*Chars`, `*Lines`, `*Autospacing`, `start`/`end`) and writes `0`
    /// for those inherited from the style chain.
    ///
    /// Errors, before any change: [`Self::write_gate_for`]
    /// ([`Operation::Format`]); [`Error::UnsupportedContext`] (block-level
    /// content control or custom XML), [`Error::InsideField`] (a run of it
    /// is in a field), [`Error::TrackedPropertyChange`] (`w:pPrChange`, or a
    /// mark `w:rPrChange`), [`Error::InsideRevision`] (a tracked paragraph
    /// mark); [`Error::DuplicateProperty`]; [`Error::StyleChainTooDeep`];
    /// dry-run failures as for [`Self::format_run`].
    pub fn format_paragraph(&mut self, p: ParaRef, f: &ParagraphFormat) -> Result<()> {
        self.write_gate_for(Operation::Format)?;
        self.check_formattable_paragraph(p)?;
        let (ppr, path) = self.para_container(p)?;
        let style = ppr
            .and_then(|e| e.elements().find(|c| c.is(ParagraphStyleId::QNAME)))
            .and_then(|s| s.attr(VAL))
            .map(str::to_owned);
        let inherited = |el: &'static str, attr: &'static str| self.inherited_ppr_attr(style.as_deref(), el, attr);
        let plan = plan_paragraph(ppr, f, &inherited)?;
        if plan.props.is_empty() {
            return Ok(());
        }
        self.check_prefixes(p.story, &path, ppr, &plan)?;
        self.write_para_plan(p, &plan)
    }

    pub(crate) fn write_para_plan(&mut self, p: ParaRef, plan: &ContainerPlan) -> Result<()> {
        let max_depth = self.pkg.parse_options().max_depth;
        self.with_para(p, |para| {
            // Replacements start from an empty property, so only depth and
            // prefix binding can prevent inserting the planned children.
            if plan.has_nested_children()
                && para.path().len() + 4 > max_depth
            {
                return Err(Error::Core(ooxml_core::Error::TooDeep { limit: max_depth, position: 0 }));
            }
            if para.node().elements().any(is::<ParagraphProperties>) {
                let ppr = para.child_mut::<ParagraphProperties>().expect("exists");
                for op in &plan.props {
                    if op.existing.is_none() && !op.remove_element {
                        check_ppr(&ppr, op)?;
                    }
                }
            } else {
                para.check_insert_at::<ParagraphProperties>(slot_index::<P>(para.node(), ParagraphProperties::QNAME))?;
                check_new_container_child(para, max_depth)?;
            }
            Ok(())
        })?;
        self.with_para(p, |para| {
            let emptied = {
                let mut ppr = para.get_or_insert::<ParagraphProperties>()?;
                for op in &plan.props {
                    apply_ppr(&mut ppr, op)?;
                }
                plan.removes_only() && is_empty_container(ppr.node())
            };
            if emptied {
                para.remove::<ParagraphProperties>();
            }
            Ok(())
        })?;
        self.bump(p);
        self.reindex(p.story);
        Ok(())
    }

    /// Style setters (§5) reuse the planner for `w:pStyle` / `w:rStyle`.
    pub(crate) fn plan_style_ref(&self, target: StyleTarget, id: Option<&str>) -> Result<Option<ContainerPlan>> {
        let (container, kind) = match target {
            StyleTarget::Para(p) => (self.para_container(p)?.0, Kind::PStyle),
            StyleTarget::Run(r) => (self.run_container(r)?.0, Kind::RStyle),
        };
        let mut pl = Planner::new(container);
        match id {
            Some(id) => pl.val(kind, Prop::Set(id.to_owned()), &[])?,
            None => pl.val(kind, Prop::Clear, &[])?,
        }
        Ok((!pl.plan.props.is_empty()).then_some(pl.plan))
    }

    pub(crate) fn write_style_ref(&mut self, target: StyleTarget, plan: ContainerPlan) -> Result<()> {
        match target {
            StyleTarget::Para(p) => {
                self.check_formattable_paragraph(p)?;
                let (ppr, path) = self.para_container(p)?;
                self.check_prefixes(p.story, &path, ppr, &plan)?;
                self.write_para_plan(p, &plan)
            }
            StyleTarget::Run(r) => {
                self.check_formattable_run(r)?;
                let (rpr, path) = self.run_container(r)?;
                self.check_prefixes(r.para.story, &path, rpr, &plan)?;
                self.write_run_plans(vec![(r, plan)])
            }
        }
    }
}

/// What a style reference is written on.
#[derive(Clone, Copy, Debug)]
pub(crate) enum StyleTarget {
    Para(ParaRef),
    Run(RunRef),
}

