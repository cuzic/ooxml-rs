//! ADR-0039 M3 CF: a typed read of a worksheet's standard conditional formats.
//!
//! `differential_format_node` and `conditional_format_blocks` return raw nodes; this reads the
//! pieces a script-facing layer needs into plain values. No `dxfs` index leaves it: a rule's
//! differential format is read through its `dxfId` into [`DxfRead`].

use ooxml_core::{ElementSpec, QName, RawNode};
use ooxml_schema::sml;

use crate::cell_style_read::{font_flag, GroupRead};
use crate::condfmt::{priorities, x14_id};
use crate::error::Result;
use crate::registry::format::{Border, Color, Fill};
use crate::registry::read::{border_from_node, color_from_node, declared_font_from_node, fill_from_node};
use crate::{DeclaredFlags, DeclaredFont, Worksheet, x14};

/// A `cfvo` threshold as written.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfvoRead {
    /// `type`.
    pub kind: String,
    /// `val` as text.
    pub val: Option<String>,
    /// `gte`.
    pub gte: Option<bool>,
}

/// A rule's `colorScale`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfColorScaleRead {
    /// The thresholds.
    pub cfvo: Vec<CfvoRead>,
    /// The colours; `None` for one the Rust types cannot represent.
    pub colors: Vec<Option<Color>>,
}

/// A rule's `dataBar` (the 2007 form; an x14 extension beside it is not read).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfDataBarRead {
    /// The thresholds.
    pub cfvo: Vec<CfvoRead>,
    /// The colour; `None` when absent or not representable.
    pub color: Option<Color>,
    /// `showValue`.
    pub show_value: Option<bool>,
    /// `minLength`.
    pub min_length: Option<u32>,
    /// `maxLength`.
    pub max_length: Option<u32>,
}

/// A rule's `iconSet`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfIconSetRead {
    /// `iconSet`.
    pub name: Option<String>,
    /// The thresholds.
    pub cfvo: Vec<CfvoRead>,
    /// `showValue`.
    pub show_value: Option<bool>,
    /// `percent`.
    pub percent: Option<bool>,
    /// `reverse`.
    pub reverse: Option<bool>,
}

/// A differential format as written; a group it does not have is `None`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DxfRead {
    /// `numFmt` code.
    pub num_fmt: Option<GroupRead<String>>,
    /// `font`.
    pub font: Option<GroupRead<DeclaredFont>>,
    /// `fill`.
    pub fill: Option<GroupRead<Fill>>,
    /// `border`.
    pub border: Option<GroupRead<Border>>,
    /// The `dxf` has an `alignment`, `protection` or extension the reader does not carry.
    pub other: bool,
    /// Font booleans as written.
    pub flags: DeclaredFlags,
}

/// One `cfRule` as written.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfRuleRead {
    /// `type`.
    pub kind: String,
    /// `priority`.
    pub priority: Option<u32>,
    /// `operator`.
    pub operator: Option<String>,
    /// `text`.
    pub text: Option<String>,
    /// `timePeriod`.
    pub time_period: Option<String>,
    /// The `formula` children.
    pub formulas: Vec<String>,
    /// `stopIfTrue`.
    pub stop_if_true: Option<bool>,
    /// `aboveAverage`.
    pub above_average: Option<bool>,
    /// `percent`.
    pub percent: Option<bool>,
    /// `bottom`.
    pub bottom: Option<bool>,
    /// `rank`.
    pub rank: Option<i64>,
    /// `stdDev`.
    pub std_dev: Option<i64>,
    /// `equalAverage`.
    pub equal_average: Option<bool>,
    /// The differential format `dxfId` names (`None` without one, or when it names none).
    pub dxf: Option<DxfRead>,
    /// The rule has a `dxfId` that names no differential format of the workbook (a broken file).
    pub dxf_missing: bool,
    /// `colorScale`.
    pub color_scale: Option<CfColorScaleRead>,
    /// `dataBar`.
    pub data_bar: Option<CfDataBarRead>,
    /// `iconSet`.
    pub icon_set: Option<CfIconSetRead>,
}

/// One `conditionalFormatting` block.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfBlockRead {
    /// `sqref`.
    pub sqref: String,
    /// `pivot`.
    pub pivot: bool,
    /// Its rules.
    pub rules: Vec<CfRuleRead>,
}

/// A sheet's standard conditional formats.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CfRead {
    /// The blocks in document order.
    pub blocks: Vec<CfBlockRead>,
    /// Every priority in use, 2007 and x14 rules both.
    pub used_priorities: Vec<u32>,
    /// x14 rules with no 2007 rule linked to them (they cannot be read as a standard rule).
    pub standalone_x14: usize,
}

fn q(local: &'static str) -> QName {
    QName::new("", local)
}

fn flag(n: &RawNode, name: &'static str) -> Option<bool> {
    n.attr(q(name)).and_then(|v| ooxml_core::value::parse_bool(v.trim()))
}

fn int<T: std::str::FromStr>(n: &RawNode, name: &'static str) -> Option<T> {
    n.attr(q(name)).and_then(|v| v.trim().parse().ok())
}

fn cfvos(n: &RawNode) -> Vec<CfvoRead> {
    n.elements()
        .filter(|e| e.is(sml::ConditionalFormatValueObject::QNAME))
        .map(|e| CfvoRead { kind: e.attr(q("type")).unwrap_or_default().to_owned(), val: e.attr(q("val")).map(str::to_owned), gte: flag(e, "gte") })
        .collect()
}

fn dxf_read(dxf: &RawNode) -> DxfRead {
    let child = |q: QName| dxf.elements().find(|e| e.is(q));
    let font_node = child(sml::Font::QNAME);
    let font = font_node.map(|n| declared_font_from_node(n).map_or(GroupRead::NotExpressible, GroupRead::Value));
    let mut flags = DeclaredFlags::default();
    if let (Some(f), Some(GroupRead::Value(_))) = (font_node, &font) {
        flags.bold = font_flag(f, "b");
        flags.italic = font_flag(f, "i");
        flags.strike = font_flag(f, "strike");
        flags.outline = font_flag(f, "outline");
        flags.shadow = font_flag(f, "shadow");
        flags.condense = font_flag(f, "condense");
        flags.extend = font_flag(f, "extend");
    }
    let num_fmt = child(sml::NumberingFormat::QNAME).map(|n| {
        n.attr(q("formatCode")).map(str::to_owned).map_or(GroupRead::NotExpressible, GroupRead::Value)
    });
    DxfRead {
        num_fmt,
        font,
        fill: child(sml::Fill::QNAME).map(|n| fill_from_node(n).ok().map_or(GroupRead::NotExpressible, GroupRead::Value)),
        border: child(sml::Border::QNAME).map(|n| border_from_node(n).ok().map_or(GroupRead::NotExpressible, GroupRead::Value)),
        other: child(sml::Alignment::QNAME).is_some()
            || child(sml::Protection::QNAME).is_some()
            || dxf.elements().any(|e| e.name().local() == "extLst"),
        flags,
    }
}

impl Worksheet<'_> {
    /// The sheet's standard conditional formats, each rule's differential format resolved (ADR-0039 M3 CF).
    pub fn conditional_formats(&mut self) -> Result<CfRead> {
        let part = self.wb.sheets[self.sheet].part.clone().expect("worksheet");
        let root = self.wb.pkg.xml_part(&part)?.root().clone();
        let (used, _) = priorities(&root);
        let mut linked = Vec::new();
        let mut blocks = Vec::new();
        let mut wanted = Vec::new();
        for b in root.elements().filter(|e| e.is(sml::ConditionalFormatting::QNAME)) {
            let mut rules = Vec::new();
            for r in b.elements().filter(|e| e.is(sml::ConditionalFormattingRule::QNAME)) {
                linked.extend(x14_id(r));
                let dxf_id: Option<u32> = int(r, "dxfId");
                wanted.extend(dxf_id);
                let sub = |q: QName| r.elements().find(|e| e.is(q));
                let color_of = |n: &RawNode| n.elements().find(|e| e.is(sml::Color::QNAME)).and_then(color_from_node);
                rules.push((dxf_id, CfRuleRead {
                    kind: r.attr(q("type")).unwrap_or_default().to_owned(),
                    priority: int(r, "priority"),
                    operator: r.attr(q("operator")).map(str::to_owned),
                    text: r.attr(q("text")).map(str::to_owned),
                    time_period: r.attr(q("timePeriod")).map(str::to_owned),
                    formulas: r.elements().filter(|e| e.is(sml::Formula::QNAME)).map(|e| e.text().into_owned()).collect(),
                    stop_if_true: flag(r, "stopIfTrue"),
                    above_average: flag(r, "aboveAverage"),
                    percent: flag(r, "percent"),
                    bottom: flag(r, "bottom"),
                    rank: int(r, "rank"),
                    std_dev: int(r, "stdDev"),
                    equal_average: flag(r, "equalAverage"),
                    dxf: None,
                    dxf_missing: false,
                    color_scale: sub(sml::ColorScale::QNAME).map(|n| CfColorScaleRead {
                        cfvo: cfvos(n),
                        colors: n.elements().filter(|e| e.is(sml::Color::QNAME)).map(color_from_node).collect(),
                    }),
                    data_bar: sub(sml::DataBar::QNAME).map(|n| CfDataBarRead {
                        cfvo: cfvos(n),
                        color: color_of(n),
                        show_value: flag(n, "showValue"),
                        min_length: int(n, "minLength"),
                        max_length: int(n, "maxLength"),
                    }),
                    icon_set: sub(sml::IconSet::QNAME).map(|n| CfIconSetRead {
                        name: n.attr(q("iconSet")).map(str::to_owned),
                        cfvo: cfvos(n),
                        show_value: flag(n, "showValue"),
                        percent: flag(n, "percent"),
                        reverse: flag(n, "reverse"),
                    }),
                }));
            }
            blocks.push((b.attr(q("sqref")).unwrap_or_default().to_owned(), flag(b, "pivot").unwrap_or(false), rules));
        }
        let standalone_x14 = x14::exts(&root, x14::URI_CF)
            .iter()
            .flat_map(|(_, ext)| ext.elements().filter(|e| e.is(x14::ConditionalFormattings::QNAME)))
            .flat_map(|cfs| cfs.elements().filter(|e| e.is(x14::ConditionalFormatting::QNAME)))
            .flat_map(|cf| cf.elements().filter(|e| e.is(x14::CfRule::QNAME)))
            .filter(|r| !r.attr(q("id")).is_some_and(|id| linked.iter().any(|l| l.eq_ignore_ascii_case(id))))
            .count();
        let nodes = self.wb.differential_format_nodes(&wanted)?;
        let read_dxf = |id: u32| nodes.iter().find(|(i, _)| *i == id).map(|(_, n)| dxf_read(n));
        let blocks = blocks
            .into_iter()
            .map(|(sqref, pivot, rules)| CfBlockRead {
                sqref,
                pivot,
                rules: rules.into_iter().map(|(id, mut r)| {
                    r.dxf = id.and_then(read_dxf);
                    r.dxf_missing = id.is_some() && r.dxf.is_none();
                    r
                }).collect(),
            })
            .collect();
        Ok(CfRead { blocks, used_priorities: used.into_iter().flatten().collect(), standalone_x14 })
    }
}

impl Worksheet<'_> {
    /// The priorities in use (x14 included) and the number of standard rules: all `add` needs, without
    /// reading any rule or format.
    pub fn conditional_format_priorities(&mut self) -> Result<(Vec<u32>, usize)> {
        let part = self.wb.sheets[self.sheet].part.clone().expect("worksheet");
        let root = self.wb.pkg.xml_part(&part)?.root().clone();
        let count = root
            .elements()
            .filter(|e| e.is(sml::ConditionalFormatting::QNAME))
            .map(|b| b.elements().filter(|e| e.is(sml::ConditionalFormattingRule::QNAME)).count())
            .sum();
        Ok((priorities(&root).0.into_iter().flatten().collect(), count))
    }
}

impl crate::Workbook {
    /// The `dxfs` index `add_differential_format` would return for `d`, without changing anything
    /// (an equal entry is reused, else the next one).
    pub(crate) fn planned_dxf_index(&mut self, d: &crate::DxfFormat) -> Result<u32> {
        self.styles()?;
        let st = self.registries.styles.take().expect("activated");
        let plan = st.plan_dxf(self, d);
        self.registries.styles = Some(st);
        Ok(plan?.s)
    }
}

#[cfg(test)]
mod tests {
    use crate::{CfOperator, DxfFormat, Journal, Rule, RuleKind, SheetRef, Workbook};

    fn cell_is(priority: u32, formula: &str) -> Rule {
        Rule::new(RuleKind::CellIs(CfOperator::GreaterThan, formula.into(), None)).with_priority(Some(priority), 0)
    }

    fn reopened(j: &mut Journal) -> Journal {
        Journal::from_bytes(j.to_bytes().unwrap()).unwrap()
    }

    fn dxf_count(j: &mut Journal) -> u32 {
        Workbook::from_bytes(j.to_bytes().unwrap()).unwrap().dxf_count().unwrap()
    }

    #[test]
    fn a_rule_with_a_format_reads_back_typed() {
        let mut j = Journal::new().unwrap();
        j.add_conditional_format(SheetRef::Index(0), "A1:A5", &cell_is(1, "10"), Some(DxfFormat::new().set_bold())).unwrap();
        let read = reopened(&mut j).conditional_formats(SheetRef::Index(0)).unwrap();
        assert_eq!(read.used_priorities, [1]);
        assert_eq!(read.standalone_x14, 0);
        let [block] = read.blocks.as_slice() else { panic!("one block") };
        assert_eq!(block.sqref, "A1:A5");
        let rule = &block.rules[0];
        assert_eq!((rule.kind.as_str(), rule.operator.as_deref(), rule.formulas.as_slice()), ("cellIs", Some("greaterThan"), ["10".to_owned()].as_slice()));
        let font = match &rule.dxf.as_ref().unwrap().font {
            Some(crate::GroupRead::Value(f)) => f.font.bold,
            other => panic!("{other:?}"),
        };
        assert!(font);
    }

    #[test]
    fn equal_formats_share_one_dxf_and_different_ones_do_not() {
        let mut j = Journal::new().unwrap();
        let bold = || Some(DxfFormat::new().set_bold());
        j.add_conditional_format(SheetRef::Index(0), "A1", &cell_is(1, "1"), bold()).unwrap();
        j.add_conditional_format(SheetRef::Index(0), "B1", &cell_is(2, "2"), bold()).unwrap();
        assert_eq!(dxf_count(&mut j), 1);
        j.add_conditional_format(SheetRef::Index(0), "C1", &cell_is(3, "3"), Some(DxfFormat::new().set_italic())).unwrap();
        assert_eq!(dxf_count(&mut j), 2);
        // each rule reads its own format (a rule that took a stale index would read another's)
        let read = reopened(&mut j).conditional_formats(SheetRef::Index(0)).unwrap();
        let flags: Vec<(bool, bool)> = read
            .blocks
            .iter()
            .map(|b| match &b.rules[0].dxf.as_ref().unwrap().font {
                Some(crate::GroupRead::Value(f)) => (f.font.bold, f.font.italic),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(flags, [(true, false), (true, false), (false, true)]);
    }

    #[test]
    fn a_refusal_leaves_the_bytes_identical() {
        let mut j = Journal::new().unwrap();
        j.add_conditional_format(SheetRef::Index(0), "A1", &cell_is(1, "1"), None).unwrap();
        let before = j.to_bytes().unwrap();
        // a taken priority, with a format that would have been added first
        let err = j.add_conditional_format(SheetRef::Index(0), "B1", &cell_is(1, "2"), Some(DxfFormat::new().set_bold()));
        assert!(err.is_err());
        // a formula on another sheet
        let err = j.add_conditional_format(SheetRef::Index(0), "B1", &cell_is(2, "Other!A1"), Some(DxfFormat::new().set_italic()));
        assert!(err.is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        // and the session is usable
        assert_eq!(dxf_count(&mut j), 0);
        j.add_conditional_format(SheetRef::Index(0), "B1", &cell_is(2, "2"), Some(DxfFormat::new().set_bold())).unwrap();
        assert_eq!(dxf_count(&mut j), 1);
    }

    #[test]
    fn priorities_and_count_without_reading_rules() {
        let mut j = Journal::new().unwrap();
        j.add_conditional_format(SheetRef::Index(0), "A1", &cell_is(1, "1"), Some(DxfFormat::new().set_bold())).unwrap();
        j.add_conditional_format(SheetRef::Index(0), "B1", &cell_is(5, "2"), None).unwrap();
        assert_eq!(j.conditional_format_priorities(SheetRef::Index(0)).unwrap(), (vec![1, 5], 2));
    }

    #[test]
    fn a_dxf_id_naming_no_format_is_marked() {
        let mut j = Journal::new().unwrap();
        j.add_conditional_format(SheetRef::Index(0), "A1", &cell_is(1, "1"), Some(DxfFormat::new().set_bold())).unwrap();
        let ok = reopened(&mut j).conditional_formats(SheetRef::Index(0)).unwrap();
        assert!(!ok.blocks[0].rules[0].dxf_missing);
        // the same file with the format list emptied: the rule still names dxf 0
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(j.to_bytes().unwrap())).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..z.len() {
            use std::io::{Read, Write};
            let mut f = z.by_index(i).unwrap();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            let name = f.name().unwrap().into_owned();
            if name == "xl/styles.xml" {
                let s = String::from_utf8(b).unwrap();
                let (a, rest) = s.split_once("<dxfs").unwrap();
                let end = rest.find("</dxfs>").map_or_else(|| rest.find("/>").unwrap() + 2, |e| e + 7);
                b = format!("{a}<dxfs count=\"0\"/>{}", &rest[end..]).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&b).unwrap();
        }
        let mut broken = Journal::from_bytes(out.finish().unwrap().into_inner()).unwrap();
        let read = broken.conditional_formats(SheetRef::Index(0)).unwrap();
        assert!(read.blocks[0].rules[0].dxf_missing && read.blocks[0].rules[0].dxf.is_none());
    }

    #[test]
    fn a_colour_scale_needs_no_format_and_reads_its_stops() {
        use crate::{Cfvo, Color};
        let mut j = Journal::new().unwrap();
        let rule = Rule::color_scale(vec![(Cfvo::Min, Color::Rgb(0xFFAA_0000)), (Cfvo::Max, Color::Rgb(0xFF00_AA00))]).with_priority(Some(1), 0);
        j.add_conditional_format(SheetRef::Index(0), "A1:A10", &rule, None).unwrap();
        assert_eq!(dxf_count(&mut j), 0);
        let read = reopened(&mut j).conditional_formats(SheetRef::Index(0)).unwrap();
        let cs = read.blocks[0].rules[0].color_scale.as_ref().unwrap();
        assert_eq!(cs.cfvo.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>(), ["min", "max"]);
        assert_eq!(cs.colors, [Some(Color::Rgb(0xFFAA_0000)), Some(Color::Rgb(0xFF00_AA00))]);
    }

    /// A copy of `bytes` with `xl/styles.xml` run through `f`.
    fn with_styles(bytes: Vec<u8>, f: impl Fn(String) -> String) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let mut file = z.by_index(i).unwrap();
            let mut b = Vec::new();
            file.read_to_end(&mut b).unwrap();
            let name = file.name().unwrap().into_owned();
            if name == "xl/styles.xml" {
                b = f(String::from_utf8(b).unwrap()).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&b).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    fn styles_xml(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut s = String::new();
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name("xl/styles.xml").unwrap().read_to_string(&mut s).unwrap();
        s
    }

    fn dxf_border(j: &mut Journal) -> crate::Border {
        let read = j.conditional_formats(SheetRef::Index(0)).unwrap();
        match read.blocks[0].rules[0].dxf.as_ref().unwrap().border.clone() {
            Some(crate::GroupRead::Value(b)) => b,
            other => panic!("{other:?}"),
        }
    }

    /// #1001 m2: a differential-format border with vertical/horizontal is
    /// written in schema order (after `diagonal`) and reads back.
    #[test]
    fn a_dxf_border_with_vertical_and_horizontal_round_trips() {
        use crate::{Border, Color, Side};
        let side = |style: &str, c: u32| Some(Side { style: style.into(), color: Some(Color::rgb(c)) });
        let b = Border { left: side("thin", 0xFF0000), diagonal: side("thin", 0x0000FF), vertical: side("dashed", 0x112233), horizontal: side("", 0x00FF00), ..Border::default() };
        let mut j = Journal::new().unwrap();
        let dxf = DxfFormat { border: Some(b.clone()), ..DxfFormat::new() };
        j.add_conditional_format(SheetRef::Index(0), "A1:B2", &cell_is(1, "1"), Some(dxf)).unwrap();
        let bytes = j.to_bytes().unwrap();
        let styles = styles_xml(&bytes);
        let at = |t: &str| styles.find(t).unwrap_or_else(|| panic!("{t} in {styles}"));
        assert!(at("<diagonal") < at("<vertical style=\"dashed\"") && at("<vertical") < at("<horizontal><color"), "{styles}");
        assert_eq!(dxf_border(&mut reopened(&mut j)), b);
    }

    /// #1001 m3: foreign forms. `style="none"` with a colour reads as a
    /// colour-only side; Excel's empty `<vertical/><horizontal/>` read as
    /// unset; a save without edits leaves `styles.xml` untouched.
    #[test]
    fn foreign_dxf_borders_read_as_pinned_and_save_untouched() {
        let mut j = Journal::new().unwrap();
        j.add_conditional_format(SheetRef::Index(0), "A1", &cell_is(1, "1"), Some(DxfFormat::new().set_bold())).unwrap();
        let foreign = with_styles(j.to_bytes().unwrap(), |s| {
            let (a, rest) = s.split_once("<dxfs").unwrap();
            let end = rest.find("</dxfs>").unwrap() + 7;
            format!("{a}<dxfs count=\"1\"><dxf><border><left style=\"none\"><color rgb=\"FFFF0000\"/></left><right/><vertical/><horizontal/></border></dxf></dxfs>{}", &rest[end..])
        });
        let mut opened = Journal::from_bytes(foreign.clone()).unwrap();
        let b = dxf_border(&mut opened);
        assert_eq!(b.left, Some(crate::Side { style: String::new(), color: Some(crate::Color::rgb(0xFF0000)) }));
        assert_eq!((b.right, b.vertical, b.horizontal), (None, None, None));
        assert_eq!(styles_xml(&opened.to_bytes().unwrap()), styles_xml(&foreign));
    }
}
