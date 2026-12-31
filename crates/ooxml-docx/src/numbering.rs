//! List definitions and paragraph numbering (ADR-0011 §5a).

use std::collections::{BTreeSet, hash_map::RandomState};
use std::fmt::NumBuffer;
use std::hash::BuildHasher;

use ooxml_core::package::RegistryRefusal;
use ooxml_core::{ElementSpec, LensMut, NsDecl, PartNameRequest, RawNode, RegistryPlan, Target, XmlDocument};
use ooxml_schema::wml::{
    self, AbstractNum, Indentation, Level, LevelJustification, LevelOverride, LevelText, MultiLevelType, NS_R, NS_W, Nsid,
    Numbering, NumberingFormat, NumberingId, NumberingInstance, NumberingLevelReference, NumberingProperties, Paragraph,
    ParagraphProperties, PreviousParagraphProperties, StartNumberingValue, StartOverrideNumberingValue,
};

use crate::format::{apply_ppr, apply_rpr, lexical_enum, plan_paragraph, plan_run, wml_prefix_in_scope};
use crate::{Alignment, ParagraphFormat, RunFormat};
use crate::names::{VAL, descendants, w};
use crate::{Document, Error, Operation, ParaRef, Result};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";
const W: &[NsDecl<'_>] = &[NsDecl { prefix: "w", uri: NS_W }];

/// A numbering instance id. Zero denotes suppressed numbering in Word.
pub type NumId = u32;

/// Identifier of a reusable list definition.
pub type AbstractNumId = u32;

lexical_enum!(
    /// Built-in ST_NumberFormat values.
    NumberFormat {
        /// `decimal`
        Decimal = "decimal",
        /// `upperRoman`
        UpperRoman = "upperRoman",
        /// `lowerRoman`
        LowerRoman = "lowerRoman",
        /// `upperLetter`
        UpperLetter = "upperLetter",
        /// `lowerLetter`
        LowerLetter = "lowerLetter",
        /// `ordinal`
        Ordinal = "ordinal",
        /// `cardinalText`
        CardinalText = "cardinalText",
        /// `ordinalText`
        OrdinalText = "ordinalText",
        /// `hex`
        Hex = "hex",
        /// `chicago`
        Chicago = "chicago",
        /// `ideographDigital`
        IdeographDigital = "ideographDigital",
        /// `japaneseCounting`
        JapaneseCounting = "japaneseCounting",
        /// `aiueo`
        Aiueo = "aiueo",
        /// `iroha`
        Iroha = "iroha",
        /// `decimalFullWidth`
        DecimalFullWidth = "decimalFullWidth",
        /// `decimalHalfWidth`
        DecimalHalfWidth = "decimalHalfWidth",
        /// `japaneseLegal`
        JapaneseLegal = "japaneseLegal",
        /// `japaneseDigitalTenThousand`
        JapaneseDigitalTenThousand = "japaneseDigitalTenThousand",
        /// `decimalEnclosedCircle`
        DecimalEnclosedCircle = "decimalEnclosedCircle",
        /// `decimalFullWidth2`
        DecimalFullWidth2 = "decimalFullWidth2",
        /// `aiueoFullWidth`
        AiueoFullWidth = "aiueoFullWidth",
        /// `irohaFullWidth`
        IrohaFullWidth = "irohaFullWidth",
        /// `decimalZero`
        DecimalZero = "decimalZero",
        /// `bullet`
        Bullet = "bullet",
        /// `ganada`
        Ganada = "ganada",
        /// `chosung`
        Chosung = "chosung",
        /// `decimalEnclosedFullstop`
        DecimalEnclosedFullstop = "decimalEnclosedFullstop",
        /// `decimalEnclosedParen`
        DecimalEnclosedParen = "decimalEnclosedParen",
        /// `decimalEnclosedCircleChinese`
        DecimalEnclosedCircleChinese = "decimalEnclosedCircleChinese",
        /// `ideographEnclosedCircle`
        IdeographEnclosedCircle = "ideographEnclosedCircle",
        /// `ideographTraditional`
        IdeographTraditional = "ideographTraditional",
        /// `ideographZodiac`
        IdeographZodiac = "ideographZodiac",
        /// `ideographZodiacTraditional`
        IdeographZodiacTraditional = "ideographZodiacTraditional",
        /// `taiwaneseCounting`
        TaiwaneseCounting = "taiwaneseCounting",
        /// `ideographLegalTraditional`
        IdeographLegalTraditional = "ideographLegalTraditional",
        /// `taiwaneseCountingThousand`
        TaiwaneseCountingThousand = "taiwaneseCountingThousand",
        /// `taiwaneseDigital`
        TaiwaneseDigital = "taiwaneseDigital",
        /// `chineseCounting`
        ChineseCounting = "chineseCounting",
        /// `chineseLegalSimplified`
        ChineseLegalSimplified = "chineseLegalSimplified",
        /// `chineseCountingThousand`
        ChineseCountingThousand = "chineseCountingThousand",
        /// `koreanDigital`
        KoreanDigital = "koreanDigital",
        /// `koreanCounting`
        KoreanCounting = "koreanCounting",
        /// `koreanLegal`
        KoreanLegal = "koreanLegal",
        /// `koreanDigital2`
        KoreanDigital2 = "koreanDigital2",
        /// `vietnameseCounting`
        VietnameseCounting = "vietnameseCounting",
        /// `russianLower`
        RussianLower = "russianLower",
        /// `russianUpper`
        RussianUpper = "russianUpper",
        /// `none`
        None = "none",
        /// `numberInDash`
        NumberInDash = "numberInDash",
        /// `hebrew1`
        Hebrew1 = "hebrew1",
        /// `hebrew2`
        Hebrew2 = "hebrew2",
        /// `arabicAlpha`
        ArabicAlpha = "arabicAlpha",
        /// `arabicAbjad`
        ArabicAbjad = "arabicAbjad",
        /// `hindiVowels`
        HindiVowels = "hindiVowels",
        /// `hindiConsonants`
        HindiConsonants = "hindiConsonants",
        /// `hindiNumbers`
        HindiNumbers = "hindiNumbers",
        /// `hindiCounting`
        HindiCounting = "hindiCounting",
        /// `thaiLetters`
        ThaiLetters = "thaiLetters",
        /// `thaiNumbers`
        ThaiNumbers = "thaiNumbers",
        /// `thaiCounting`
        ThaiCounting = "thaiCounting",
        /// `bahtText`
        BahtText = "bahtText",
        /// `dollarText`
        DollarText = "dollarText",
    }
);

lexical_enum!(
    /// Separator following the numbering symbol.
    LevelSuffix {
        /// Tab stop.
        Tab = "tab",
        /// Single space.
        Space = "space",
        /// No separator.
        Nothing = "nothing",
    }
);

/// One level in an abstract numbering definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelSpec {
    /// Zero-based level (0 through 8).
    pub level: u8,
    /// Numbering system for this level.
    pub format: NumberFormat,
    /// Marker text with optional %1 through %9 references.
    pub text: String,
    /// Initial counter value.
    pub start: Option<u32>,
    /// Marker alignment.
    pub alignment: Option<Alignment>,
    /// Separator after the marker.
    pub suffix: Option<LevelSuffix>,
    /// Display referenced numbers as decimal digits.
    pub is_legal: bool,
    /// Paragraph properties supplied by the level.
    pub paragraph: ParagraphFormat,
    /// Formatting of the marker.
    pub run: RunFormat,
}

/// A nine-level list template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListTemplate {
    /// Bullets with alternating markers.
    Bullet,
    /// Decimal numbering at each level.
    Decimal,
}

impl NumberFormat {
    // shortcut: variant list is hand-kept next to the enum above; add new variants here too.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        [Self::Decimal,Self::UpperRoman,Self::LowerRoman,Self::UpperLetter,Self::LowerLetter,Self::Ordinal,Self::CardinalText,Self::OrdinalText,Self::Hex,Self::Chicago,Self::IdeographDigital,Self::JapaneseCounting,Self::Aiueo,Self::Iroha,Self::DecimalFullWidth,Self::DecimalHalfWidth,Self::JapaneseLegal,Self::JapaneseDigitalTenThousand,Self::DecimalEnclosedCircle,Self::DecimalFullWidth2,Self::AiueoFullWidth,Self::IrohaFullWidth,Self::DecimalZero,Self::Bullet,Self::Ganada,Self::Chosung,Self::DecimalEnclosedFullstop,Self::DecimalEnclosedParen,Self::DecimalEnclosedCircleChinese,Self::IdeographEnclosedCircle,Self::IdeographTraditional,Self::IdeographZodiac,Self::IdeographZodiacTraditional,Self::TaiwaneseCounting,Self::IdeographLegalTraditional,Self::TaiwaneseCountingThousand,Self::TaiwaneseDigital,Self::ChineseCounting,Self::ChineseLegalSimplified].into_iter().find(|f| f.as_str() == s)
    }
}

impl Document {
    /// The `w:num/@w:numId` values of the numbering part in document order.
    /// Empty without a numbering part (or when its relationship is ambiguous);
    /// values that are not numbers are skipped. Read-only.
    pub fn numbering_ids(&self) -> Vec<NumId> {
        let Some(part) = self.numbering_part().ok().flatten() else { return vec![] };
        let Some(doc) = self.pkg.parsed_part(&part) else { return vec![] };
        doc.root().elements().filter(|n| n.is(w("num"))).filter_map(|n| numeric(n.attr(w("numId")))).collect()
    }
}

fn direct<'a>(node: &'a RawNode, name: &'static str) -> Option<&'a RawNode> {
    node.elements().find(|child| child.is(w(name)))
}

fn numeric(value: Option<&str>) -> Option<u32> {
    value?.trim().parse().ok()
}

fn registry_id(value: Option<&str>) -> Option<u32> {
    Some(u32::try_from(value?.trim().parse::<u64>().ok()?).unwrap_or(u32::MAX))
}

fn new_id(max: u32) -> Result<u32> {
    max.checked_add(1)
        .filter(|id| *id <= i32::MAX as u32)
        .ok_or(Error::NumberingIdsExhausted)
}

#[derive(Default)]
struct UsedNumbering {
    num: u32,
    abstract_num: Option<u32>,
    nsids: BTreeSet<u32>,
}

impl UsedNumbering {
    fn scan(&mut self, root: &RawNode) {
        for node in descendants(root).filter(|n| n.name().ns() == NS_W) {
            let num = match node.name().local() {
                "num" => registry_id(node.attr(w("numId"))),
                "numId" | "numIdMacAtCleanup" => registry_id(node.attr(VAL)),
                "abstractNum" | "abstractNumId" => {
                    let id = registry_id(node.attr(if node.is(w("abstractNum")) { w("abstractNumId") } else { VAL }));
                    self.abstract_num = self.abstract_num.max(id);
                    None
                }
                "nsid" => {
                    self.nsids
                        .extend(node.attr(VAL).and_then(|v| u32::from_str_radix(v.trim(), 16).ok()));
                    None
                }
                _ => None,
            };
            self.num = self.num.max(num.unwrap_or_default());
        }
    }

    fn nsid(&self) -> u32 {
        let seed = RandomState::new();
        (0..)
            .map(|i| seed.hash_one(i) as u32)
            .find(|id| !self.nsids.contains(id))
            .expect("available nsid")
    }
}

impl Document {
    fn numbering_part(&self) -> Result<Option<String>> {
        let relationships = self.pkg.relationships(self.main_part_name())?;
        let mut targets = relationships.by_type(REL);
        let Some(rel) = targets.next() else { return Ok(None) };
        if targets.next().is_some() {
            return Err(Error::InvalidNumbering);
        }
        let name = relationships
            .resolve(rel)
            .and_then(|name| self.pkg.part_name(&name))
            .ok_or(Error::InvalidNumbering)?;
        Ok(Some(name.to_owned()))
    }

    fn used_numbering(&mut self, part: Option<&str>) -> Result<UsedNumbering> {
        let mut parts = self.registry_parts(&["numbering", "styles", "stylesWithEffects"])?;
        if let Some(part) = part
            && !parts.iter().any(|name| name == part)
        {
            parts.push(part.into());
        }
        let mut used = UsedNumbering::default();
        for part in parts {
            used.scan(self.pkg.xml_part(&part)?.root());
        }
        Ok(used)
    }

    /// Add a list definition and an instance. Creates a numbering part when needed.
    pub fn create_list(&mut self, template: ListTemplate) -> Result<NumId> {
        self.write_gate_for(Operation::Structure)?;
        let part = self.numbering_part()?;
        let used = self.used_numbering(part.as_deref())?;
        let num = new_id(used.num)?;
        let abstract_num = used.abstract_num.map_or(Ok(0), new_id)?;
        self.add_definition(part, abstract_num, used.nsid(), |definition| {
            for level in 0_usize..9 {
                let mut lvl = definition.insert::<Level>()?;
                lvl.set_attr(w("ilvl"), level.format_into(&mut NumBuffer::new()))?;
                lvl.insert::<StartNumberingValue>()?.set_attr(VAL, "1")?;
                let (format, text) = match template {
                    ListTemplate::Bullet => ("bullet", ["•", "○", "▪"][level % 3].into()),
                    ListTemplate::Decimal => ("decimal", format!("%{}.", level + 1)),
                };
                lvl.insert::<NumberingFormat>()?.set_attr(VAL, format)?;
                lvl.insert::<LevelText>()?.set_attr(VAL, &text)?;
                lvl.insert::<LevelJustification>()?.set_attr(VAL, "left")?;
                let mut ppr = lvl.insert::<PreviousParagraphProperties>()?;
                let mut indent = ppr.insert::<Indentation>()?;
                indent.set_attr(w("left"), ((level + 1) * 720).format_into(&mut NumBuffer::new()))?;
                indent.set_attr(w("hanging"), "360")?;
            }
            Ok(())
        }, Some(num))?;
        Ok(num)
    }

    /// Add a reusable definition with distinct levels, creating the numbering part if needed.
    pub fn add_abstract_numbering(&mut self, levels: &[LevelSpec]) -> Result<AbstractNumId> {
        self.write_gate_for(Operation::Structure)?;
        if levels.is_empty() {
            return Err(Error::InvalidValue { what: "list levels", value: "empty".into() });
        }
        let mut sorted = [None; 9];
        for spec in levels {
            register_level(&mut sorted, spec.level, spec)?;
            if let Some(start) = spec.start {
                check_start(start)?;
            }
            if let Some((_, ch)) = ooxml_core::value::first_invalid_xml_char(&spec.text) {
                return Err(Error::InvalidXmlChar { ch });
            }
            for tail in spec.text.split('%').skip(1) {
                let digits = tail.as_bytes().iter().take_while(|b| b.is_ascii_digit()).count();
                if digits > 1 || tail.starts_with('0') {
                    return Err(Error::InvalidValue { what: "list level reference", value: spec.text.clone() });
                }
            }
        }
        let part = self.numbering_part()?;
        let used = self.used_numbering(part.as_deref())?;
        let id = used.abstract_num.map_or(Ok(0), new_id)?;
        let nsid = (1..=u32::MAX).chain([0]).find(|n| !used.nsids.contains(n)).ok_or(Error::NumberingIdsExhausted)?;
        self.add_definition(part, id, nsid, |definition| {
            for spec in sorted.into_iter().flatten() {
                write_level(definition, spec)?;
            }
            Ok(())
        }, None)?;
        Ok(id)
    }

    /// Create a list instance with optional per-level starting values.
    pub fn add_numbering_instance(&mut self, abstract_num: AbstractNumId, start_overrides: &[(u8, u32)]) -> Result<NumId> {
        self.write_gate_for(Operation::Structure)?;
        let mut sorted = [None; 9];
        for &(level, start) in start_overrides {
            register_level(&mut sorted, level, start)?;
            check_start(start)?;
        }
        let part = self.numbering_part()?.ok_or(Error::InvalidNumbering)?;
        let mut xml = self.pkg.xml_part(&part)?.clone();
        let mut numbering = xml.lens_mut::<Numbering>()?;
        if numbering.node().elements().filter(|n| {
            n.is(w("abstractNum")) && numeric(n.attr(w("abstractNumId"))) == Some(abstract_num)
        }).count() != 1 {
            return Err(Error::InvalidNumbering);
        }
        let num = new_id(self.used_numbering(Some(&part))?.num)?;
        let mut instance = append_num(&mut numbering, num, abstract_num)?;
        for (level, start) in sorted.into_iter().enumerate() {
            if let Some(start) = start {
                let mut item = instance.insert::<LevelOverride>()?;
                item.set_attr(w("ilvl"), level.format_into(&mut NumBuffer::new()))?;
                item.insert::<StartOverrideNumberingValue>()?.set_attr(VAL, start.format_into(&mut NumBuffer::new()))?;
            }
        }
        self.save_numbering(Some(part), xml)?;
        Ok(num)
    }

    fn add_definition(
        &mut self,
        part: Option<String>,
        abstract_num: AbstractNumId,
        nsid: u32,
        write_levels: impl FnOnce(&mut LensMut<'_, AbstractNum>) -> Result<()>,
        instance: Option<NumId>,
    ) -> Result<()> {
        let mut xml = match &part {
            Some(part) => self.pkg.xml_part(part)?.clone(),
            None => XmlDocument::parse_with(format!(r#"<w:numbering xmlns:w="{NS_W}"/>"#).as_bytes(), &self.pkg.parse_options())?,
        };
        let mut numbering = xml.lens_mut::<Numbering>()?;
        let mut definition = numbering.insert_with_ns::<AbstractNum>(W)?;
        definition.set_attr(w("abstractNumId"), abstract_num.format_into(&mut NumBuffer::new()))?;
        definition.insert::<Nsid>()?.set_attr(VAL, &format!("{:08X}", nsid))?;
        definition.insert::<MultiLevelType>()?.set_attr(VAL, "hybridMultilevel")?;
        write_levels(&mut definition)?;
        if let Some(num) = instance {
            append_num(&mut numbering, num, abstract_num)?;
        }
        self.save_numbering(part, xml)
    }

    fn save_numbering(&mut self, part: Option<String>, xml: XmlDocument) -> Result<()> {
        let mut plan = RegistryPlan::new(&self.pkg);
        let part = if let Some(part) = part {
            plan.stage_part(&self.pkg, &part, xml)?;
            part
        } else {
            let name = match plan.add_part(
                &self.pkg,
                PartNameRequest::Exact("word/numbering.xml".into()),
                CONTENT_TYPE,
                xml.clone(),
            ) {
                Err(ooxml_core::Error::RegistryRefused {
                    reason: RegistryRefusal::NameInUse { .. },
                    ..
                }) => plan.add_part(
                    &self.pkg,
                    PartNameRequest::Numbered("word/numbering{}.xml".into()),
                    CONTENT_TYPE,
                    xml,
                )?,
                result => result?,
            };
            let main = self.main_part_name();
            let id = plan.add_relationship(&self.pkg, Some(main), REL, Target::Part(name.clone()))?;
            if descendants(self.story_root_node(crate::StoryIndex::MAIN)).any(|node| {
                node.attrs()
                    .iter()
                    .any(|a| a.name().ns() == NS_R && a.value().eq_ignore_ascii_case(&id))
            }) {
                return Err(Error::RelIdReferenced { id });
            }
            name
        };
        self.pkg.apply(plan)?;
        self.numbering_part = Some(part);
        Ok(())
    }

    /// Apply an existing list at a zero-based level (0 through 8).
    pub fn apply_list(&mut self, para: ParaRef, num: NumId, level: u8) -> Result<()> {
        self.write_gate_for(Operation::Structure)?;
        check_level(level)?;
        let part = self.numbering_part()?.ok_or(Error::UnknownNumId { id: num })?;
        find_num(self.pkg.xml_part(&part)?.root(), num)?;
        self.check_list_target(para)?;
        let props = self.paragraph_at(para).and_then(|p| direct_num(p.raw()));
        let (mut num_buf, mut level_buf) = (NumBuffer::new(), NumBuffer::new());
        let num_value = num.format_into(&mut num_buf);
        let level_value = level.format_into(&mut level_buf);
        if props.is_some_and(|props| {
            direct(props, "numId").and_then(|n| n.attr(VAL)) == Some(num_value)
                && direct(props, "ilvl").and_then(|n| n.attr(VAL)) == Some(level_value)
        }) {
            return Ok(());
        }
        self.check_num_write(para, Some(level))?;
        self.write_num(para, num, Some(level))?;
        self.reindex(para.story());
        self.bump(para);
        Ok(())
    }

    /// Create a fresh instance starting at `start` and reassign this
    /// paragraph and later paragraphs in its story with the same direct id.
    /// Numbering inherited solely from styles keeps its original instance.
    /// Duplicate level overrides in the source instance return `InvalidNumbering`.
    pub fn restart_list(&mut self, para: ParaRef, start: u32) -> Result<NumId> {
        self.write_gate_for(Operation::Structure)?;
        self.check_list_target(para)?;
        check_start(start)?;
        let props = direct_num(self.paragraph_at(para).expect("checked paragraph").raw()).ok_or(Error::InvalidNumbering)?;
        let id = num_id(props).filter(|id| *id != 0).ok_or(Error::InvalidNumbering)?;
        let level = direct(props, "ilvl")
            .map_or(Some(0), |n| n.attr(VAL)?.trim().parse::<u8>().ok())
            .ok_or(Error::InvalidNumbering)?;
        check_level(level)?;
        let part = self.numbering_part()?.ok_or(Error::UnknownNumId { id })?;
        let new_num = new_id(self.used_numbering(Some(&part))?.num)?;
        let mut xml = self.pkg.xml_part(&part)?.clone();
        let old = find_num(xml.root(), id)?;
        let abstract_id = numeric(direct(old, "abstractNumId").and_then(|n| n.attr(VAL))).ok_or(Error::InvalidNumbering)?;
        let root = xml.lens::<Numbering>()?;
        let old = root
            .children::<NumberingInstance>()
            .find(|n| numeric(n.attr(w("numId"))) == Some(id))
            .expect("checked");
        let mut levels = BTreeSet::new();
        let mut overrides = Vec::new();
        for node in old.children::<LevelOverride>() {
            if let Some(level) = numeric(node.attr(w("ilvl")))
                && !levels.insert(level)
            {
                return Err(Error::InvalidNumbering);
            }
            overrides.push(node.detach_as::<LevelOverride>(&[])?);
        }
        let mut numbering = xml.lens_mut::<Numbering>()?;
        let mut instance = append_num(&mut numbering, new_num, abstract_id)?;
        for old in overrides {
            instance.insert_detached(&old)?;
        }
        let mut restart = match instance.child_mut_by::<LevelOverride>(|n| numeric(n.attr(w("ilvl"))) == Some(u32::from(level))) {
            Some(existing) => existing,
            None => {
                let mut added = instance.insert::<LevelOverride>()?;
                added.set_attr(w("ilvl"), level.format_into(&mut NumBuffer::new()))?;
                added
            }
        };
        restart
            .get_or_insert::<StartOverrideNumberingValue>()?
            .set_attr(VAL, start.format_into(&mut NumBuffer::new()))?;

        let affected: Vec<_> = self
            .story_at(para.story())
            .expect("checked story")
            .paragraphs()
            .skip(para.index())
            .filter(|p| direct_num(p.raw()).and_then(num_id) == Some(id))
            .map(|p| p.para_ref())
            .collect();
        for &p in &affected {
            self.check_list_target(p)?;
            self.check_num_write(p, None)?;
        }
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, &part, xml)?;
        self.pkg.apply(plan)?;
        for p in affected {
            self.write_num(p, new_num, None)?;
            self.bump(p);
        }
        Ok(new_num)
    }

    /// Remove direct numbering, suppressing any inherited style numbering.
    pub fn remove_from_list(&mut self, para: ParaRef) -> Result<()> {
        self.write_gate_for(Operation::Structure)?;
        self.check_list_target(para)?;
        let p = self.paragraph_at(para).expect("checked paragraph");
        let ppr = direct(p.raw(), "pPr");
        let style = ppr.and_then(|n| direct(n, "pStyle")).and_then(|n| n.attr(VAL));
        let suppress = self.inherited_numbering(style)?.is_some_and(|id| id != 0);
        let current = direct_num(p.raw());
        if suppress {
            if current.is_some_and(|props| num_id(props) == Some(0) && direct(props, "ilvl").is_none()) {
                return Ok(());
            }
            self.check_num_write(para, None)?;
            self.with_para(para, |p| {
                let mut ppr = p.get_or_insert_with_ns::<ParagraphProperties>(W)?;
                let mut props = ppr.get_or_insert_with_ns::<NumberingProperties>(W)?;
                props.remove::<NumberingLevelReference>();
                props.get_or_insert_with_ns::<NumberingId>(W)?.set_attr(VAL, "0")?;
                Ok(())
            })?;
            self.reindex(para.story());
        } else if current.is_some() {
            self.with_para(para, |p| {
                p.child_mut::<ParagraphProperties>()
                    .expect("existing pPr")
                    .remove::<NumberingProperties>();
                Ok(())
            })?;
        } else {
            return Ok(());
        }
        self.bump(para);
        Ok(())
    }

    fn check_list_target(&self, para: ParaRef) -> Result<()> {
        self.para_location(para)?;
        self.check_structure_neighbour(para)?;
        let p = self.paragraph_at(para).expect("checked paragraph");
        let Some(ppr) = list_child(p.raw(), ParagraphProperties::QNAME)? else {
            return Ok(());
        };
        let Some(num) = list_child(ppr, NumberingProperties::QNAME)? else {
            return Ok(());
        };
        list_child(num, NumberingId::QNAME)?;
        list_child(num, NumberingLevelReference::QNAME)?;
        if num.elements().any(|n| n.is(w("ins")) || n.is(w("numberingChange"))) {
            return Err(Error::TrackedPropertyChange { element: "w:numPr" });
        }
        Ok(())
    }

    fn check_num_write(&mut self, para: ParaRef, level: Option<u8>) -> Result<()> {
        let limit = self.pkg.parse_options().max_depth;
        let (parent, item) = self.para_location(para)?;
        let mut path = parent;
        path.push(item);
        let root = self.story_root_node(para.story());
        let prefix = |path: &[usize]| wml_prefix_in_scope(root, path);
        let p = self.paragraph_at(para).expect("checked paragraph");
        let ppr = direct(p.raw(), "pPr");
        let props = ppr.and_then(|n| direct(n, "numPr"));
        for name in ["ilvl", "numId"] {
            if let Some(props) = props
                && (name == "numId" || level.is_some())
                && let Some((index, node)) = props.indexed_elements().find(|(_, n)| n.is(w(name)))
                && node.attr(VAL).is_none()
            {
                let mut attr_path = path.clone();
                for (n, child) in [(p.raw(), "pPr"), (ppr.expect("existing pPr"), "numPr")] {
                    attr_path.push(n.indexed_elements().find(|(_, e)| e.is(w(child))).expect("existing property").0);
                }
                attr_path.push(index);
                if !prefix(&attr_path) {
                    return Err(ooxml_core::Error::NamespaceNotInScope(NS_W.into()).into());
                }
            }
        }
        self.with_para(para, |p| {
            if let Some(mut ppr) = p.child_mut::<ParagraphProperties>() {
                if let Some(props) = ppr.child_mut::<NumberingProperties>() {
                    props.check_get_or_insert_with_ns::<NumberingId>(W)?;
                    if level.is_some() {
                        props.check_get_or_insert_with_ns::<NumberingLevelReference>(W)?;
                    }
                } else {
                    ppr.check_insert_with_ns::<NumberingProperties>(W)?;
                }
            } else {
                p.check_insert_with_ns::<ParagraphProperties>(W)?;
            }
            if p.path().len() + 4 > limit {
                return Err(ooxml_core::Error::TooDeep { limit, position: 0 }.into());
            }
            Ok(())
        })
    }

    fn write_num(&mut self, para: ParaRef, num: NumId, level: Option<u8>) -> Result<()> {
        self.with_para(para, |p: &mut LensMut<'_, Paragraph>| write_num_props(p, num, level))
    }

    /// The `apply_list` refusals that do not depend on the paragraph (gate, level, numbering
    /// part, instance), for `append_paragraphs_at`. `known` caches the last instance looked up.
    pub(crate) fn check_batch_list(&mut self, num: NumId, level: u8, known: &mut Option<NumId>, part: &mut Option<Option<String>>) -> Result<()> {
        self.write_gate_for(Operation::Structure)?;
        check_level(level)?;
        if part.is_none() {
            *part = Some(self.numbering_part()?);
        }
        let part = part.as_ref().and_then(|p| p.as_deref()).ok_or(Error::UnknownNumId { id: num })?;
        if *known != Some(num) {
            find_num(self.pkg.xml_part(part)?.root(), num)?;
            *known = Some(num);
        }
        Ok(())
    }
}

/// Writes `w:numPr` (`ilvl`, `numId`) into a paragraph, as `apply_list` does.
pub(crate) fn write_num_props(p: &mut LensMut<'_, Paragraph>, num: NumId, level: Option<u8>) -> Result<()> {
    let mut ppr = p.get_or_insert_with_ns::<ParagraphProperties>(W)?;
    let mut props = ppr.get_or_insert_with_ns::<NumberingProperties>(W)?;
    if let Some(level) = level {
        props
            .get_or_insert_with_ns::<NumberingLevelReference>(W)?
            .set_attr(VAL, level.format_into(&mut NumBuffer::new()))?;
    }
    props
        .get_or_insert_with_ns::<NumberingId>(W)?
        .set_attr(VAL, num.format_into(&mut NumBuffer::new()))?;
    Ok(())
}

fn list_child(parent: &RawNode, q: ooxml_core::QName) -> Result<Option<&RawNode>> {
    let mut children = parent.elements().filter(|n| n.is(q));
    let first = children.next();
    if children.next().is_some() {
        return Err(Error::InvalidNumbering);
    }
    Ok(first)
}

fn direct_num(para: &RawNode) -> Option<&RawNode> {
    direct(direct(para, "pPr")?, "numPr")
}

fn num_id(props: &RawNode) -> Option<NumId> {
    numeric(direct(props, "numId")?.attr(VAL))
}

fn check_level(level: u8) -> Result<()> {
    if level > 8 {
        return Err(Error::InvalidValue {
            what: "list level",
            value: level.to_string(),
        });
    }
    Ok(())
}

fn find_num(root: &RawNode, id: NumId) -> Result<&RawNode> {
    if !root.is(w("numbering")) {
        return Err(Error::InvalidNumbering);
    }
    let mut nodes = root
        .elements()
        .filter(|n| n.is(w("num")) && numeric(n.attr(w("numId"))) == Some(id));
    let node = nodes.next().filter(|_| id != 0).ok_or(Error::UnknownNumId { id })?;
    if nodes.next().is_some() {
        return Err(Error::InvalidNumbering);
    }
    Ok(node)
}

fn append_num<'a>(numbering: &'a mut LensMut<'_, Numbering>, id: NumId, abstract_id: u32) -> Result<LensMut<'a, NumberingInstance>> {
    let mut num = numbering.insert_with_ns::<NumberingInstance>(W)?;
    num.set_attr(w("numId"), id.format_into(&mut NumBuffer::new()))?;
    num.insert::<wml::AbstractNumId>()?
        .set_attr(VAL, abstract_id.format_into(&mut NumBuffer::new()))?;
    Ok(num)
}

fn check_start(start: u32) -> Result<()> {
    if start > i32::MAX as u32 {
        return Err(Error::InvalidValue {
            what: "list start",
            value: start.to_string(),
        });
    }
    Ok(())
}

fn register_level<T>(sorted: &mut [Option<T>; 9], level: u8, value: T) -> Result<()> {
    check_level(level)?;
    if sorted[usize::from(level)].replace(value).is_some() {
        return Err(Error::InvalidValue { what: "duplicate list level", value: level.to_string() });
    }
    Ok(())
}

fn write_level(definition: &mut LensMut<'_, AbstractNum>, spec: &LevelSpec) -> Result<()> {
    let paragraph = plan_paragraph(None, &spec.paragraph, &|_, _| Ok(None))?;
    let run = plan_run(None, &spec.run)?;
    let mut lvl = definition.insert::<Level>()?;
    lvl.set_attr(w("ilvl"), spec.level.format_into(&mut NumBuffer::new()))?;
    if let Some(start) = spec.start {
        lvl.insert::<StartNumberingValue>()?.set_attr(VAL, start.format_into(&mut NumBuffer::new()))?;
    }
    lvl.insert::<NumberingFormat>()?.set_attr(VAL, spec.format.as_str())?;
    if spec.is_legal {
        lvl.insert::<wml::IsLegalNumberingStyle>()?;
    }
    if let Some(suffix) = spec.suffix {
        lvl.insert::<wml::LevelSuffix>()?.set_attr(VAL, suffix.as_str())?;
    }
    lvl.insert::<LevelText>()?.set_attr(VAL, &spec.text)?;
    if let Some(alignment) = spec.alignment {
        lvl.insert::<LevelJustification>()?.set_attr(VAL, alignment.as_str())?;
    }
    if !paragraph.props.is_empty() {
        let mut ppr = lvl.insert::<PreviousParagraphProperties>()?.cast()?;
        for op in &paragraph.props {
            apply_ppr(&mut ppr, op)?;
        }
    }
    if !run.props.is_empty() {
        let mut rpr = lvl.insert::<wml::NumberingSymbolRunProperties>()?.cast()?;
        for op in &run.props {
            apply_rpr(&mut rpr, op)?;
        }
    }
    Ok(())
}
