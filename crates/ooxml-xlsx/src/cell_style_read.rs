//! ADR-0039 G-R1: a cell's style read per group, as written in `cellXfs`
//! (`xfId` ignored), with no `xf` index in the result (ADR-0024 F12).

use ooxml_core::{ElementSpec, QName, RawNode};
use ooxml_schema::sml;

use crate::error::Result;
use crate::registry::format::{Alignment, Border, Fill, Font, Protection};
use crate::registry::read::{border_from_node, declared_font_from_node, fill_from_node};
use crate::{DeclaredFont, Worksheet};

/// One style group of a cell: the value, or a group the Rust types cannot
/// represent (never silently defaulted).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum GroupRead<T> {
    /// The group as written.
    Value(T),
    /// The group has something the Rust types cannot represent.
    NotExpressible,
}

/// A cell's resolved style (ADR-0039 G-R1).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CellStyleRead {
    /// The number format code: a `numFmts` entry, else openpyxl's built-in table
    /// (ids 0-22, 37-49). `NotExpressible` for an id with no code (an undefined
    /// custom id, or a locale-dependent id openpyxl has no code for).
    pub num_fmt: GroupRead<String>,
    /// The font as written: absent `name`/`sz` stay absent.
    pub font: GroupRead<DeclaredFont>,
    /// The fill (`Fill::NoFill` for the default fill).
    pub fill: GroupRead<Fill>,
    /// The border.
    pub border: GroupRead<Border>,
    /// The alignment (`Alignment::default()` without an `alignment` child).
    pub alignment: GroupRead<Alignment>,
    /// The protection (`Protection::default()`, locked and not hidden, without a `protection` child).
    pub protection: GroupRead<Protection>,
    /// Boolean fields as written, which [`DeclaredFont`] and [`Alignment`] cannot say:
    /// absent is `None`, an element or attribute without `val` is `Some(true)`.
    pub flags: DeclaredFlags,
}

/// Tri-state booleans of the font and alignment groups (openpyxl semantics). All
/// `None` when the group is not expressible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeclaredFlags {
    /// `<b/>`.
    pub bold: Option<bool>,
    /// `<i/>`.
    pub italic: Option<bool>,
    /// `<strike/>`.
    pub strike: Option<bool>,
    /// `<outline/>`.
    pub outline: Option<bool>,
    /// `<shadow/>`.
    pub shadow: Option<bool>,
    /// `<condense/>`.
    pub condense: Option<bool>,
    /// `<extend/>`.
    pub extend: Option<bool>,
    /// `wrapText`.
    pub wrap_text: Option<bool>,
    /// `shrinkToFit`.
    pub shrink_to_fit: Option<bool>,
}

/// openpyxl's `BUILTIN_FORMATS` (styles/numbers.py).
const BUILTIN: &[(u32, &str)] = &[
    (0, "General"), (1, "0"), (2, "0.00"), (3, "#,##0"), (4, "#,##0.00"),
    (5, "\"$\"#,##0_);(\"$\"#,##0)"), (6, "\"$\"#,##0_);[Red](\"$\"#,##0)"),
    (7, "\"$\"#,##0.00_);(\"$\"#,##0.00)"), (8, "\"$\"#,##0.00_);[Red](\"$\"#,##0.00)"),
    (9, "0%"), (10, "0.00%"), (11, "0.00E+00"), (12, "# ?/?"), (13, "# ??/??"), (14, "mm-dd-yy"),
    (15, "d-mmm-yy"), (16, "d-mmm"), (17, "mmm-yy"), (18, "h:mm AM/PM"), (19, "h:mm:ss AM/PM"),
    (20, "h:mm"), (21, "h:mm:ss"), (22, "m/d/yy h:mm"),
    (37, "#,##0_);(#,##0)"), (38, "#,##0_);[Red](#,##0)"), (39, "#,##0.00_);(#,##0.00)"),
    (40, "#,##0.00_);[Red](#,##0.00)"),
    (41, "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)"),
    (42, "_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)"),
    (43, "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)"),
    (44, "_(\"$\"* #,##0.00_)_(\"$\"* \\(#,##0.00\\)_(\"$\"* \"-\"??_)_(@_)"),
    (45, "mm:ss"), (46, "[h]:mm:ss"), (47, "mmss.0"), (48, "##0.0E+0"), (49, "@"),
];

fn group<T>(value: Option<T>) -> GroupRead<T> {
    value.map_or(GroupRead::NotExpressible, GroupRead::Value)
}

pub(crate) fn alignment_from_node(node: &RawNode) -> Option<Alignment> {
    if node.elements().next().is_some() {
        return None;
    }
    let mut a = Alignment::default();
    for attr in node.attrs() {
        if !attr.name().ns().is_empty() {
            return None;
        }
        let v = attr.value().trim();
        match attr.name().local() {
            "horizontal" => a.horizontal = Some(v.to_owned()),
            "vertical" => a.vertical = Some(v.to_owned()),
            "textRotation" => a.rotation = Some(v.parse().ok()?),
            "wrapText" => a.wrap = ooxml_core::value::parse_bool(v)?,
            "indent" => a.indent = Some(v.parse().ok()?),
            "shrinkToFit" => a.shrink = ooxml_core::value::parse_bool(v)?,
            "readingOrder" => a.reading_order = Some(v.parse().ok()?),
            _ => return None,
        }
    }
    Some(a)
}

// ADR-0039 P
fn protection_from_node(node: &RawNode) -> Option<Protection> {
    if node.elements().next().is_some() {
        return None;
    }
    let mut p = Protection::default();
    for attr in node.attrs() {
        if !attr.name().ns().is_empty() {
            return None;
        }
        let v = ooxml_core::value::parse_bool(attr.value().trim())?;
        match attr.name().local() {
            "locked" => p.locked = v,
            "hidden" => p.hidden = v,
            _ => return None,
        }
    }
    Some(p)
}

/// A boolean child element of a font: absent `None`, without `val` true.
pub(crate) fn font_flag(font: &RawNode, local: &str) -> Option<bool> {
    // the last repeat wins, as `read_font_with` and openpyxl
    let e = font.elements().filter(|e| e.name().local() == local).last()?;
    Some(e.attr(QName::new("", "val")).and_then(|v| ooxml_core::value::parse_bool(v.trim())).unwrap_or(true))
}

fn attr_flag(node: &RawNode, name: &'static str) -> Option<bool> {
    node.attr(QName::new("", name)).and_then(|v| ooxml_core::value::parse_bool(v.trim()))
}

impl Worksheet<'_> {
    /// The `cellXfs` entry `index` per group, as written.
    pub(crate) fn style_read_of(&mut self, index: u32) -> Result<CellStyleRead> {
        let wb = &mut *self.wb;
        let Some(part) = crate::registry::styles::styles_part(wb)? else {
            // no styles part: the blank groups (openpyxl reads Calibri 11 here; see the PR)
            let blank = Font { color: None, family: None, scheme: None, name: String::new(), ..Font::default() };
            return Ok(CellStyleRead {
                num_fmt: GroupRead::Value("General".into()),
                font: GroupRead::Value(DeclaredFont { font: blank, fields: 0 }),
                fill: GroupRead::Value(Fill::NoFill),
                border: GroupRead::Value(Border::default()),
                alignment: GroupRead::Value(Alignment::default()),
                protection: GroupRead::Value(Protection::default()),
                flags: DeclaredFlags::default(),
            });
        };
        let doc = wb.pkg.xml_part(&part)?;
        let root = doc.root();
        let table = |q: QName| root.elements().find(|n| n.is(q));
        let Some(xf) = table(sml::CellFormats::QNAME).and_then(|t| t.elements().nth(index as usize)) else {
            // an `s` past `cellXfs`: nothing to read, never defaults
            return Ok(CellStyleRead {
                num_fmt: GroupRead::NotExpressible,
                font: GroupRead::NotExpressible,
                fill: GroupRead::NotExpressible,
                border: GroupRead::NotExpressible,
                alignment: GroupRead::NotExpressible,
                protection: GroupRead::NotExpressible,
                flags: DeclaredFlags::default(),
            });
        };
        // an id that is absent is 0; one that does not parse is not expressible
        let id = |name: &'static str| match xf.attr(QName::new("", name)) {
            None => Some(0),
            Some(v) => v.trim().parse::<usize>().ok(),
        };
        let pick = |q: QName, name: &'static str| table(q).and_then(|t| t.elements().nth(id(name)?));
        let font_node = pick(sml::Fonts::QNAME, "fontId");
        let font = font_node.and_then(declared_font_from_node);
        let align_node = xf.elements().find(|n| n.is(sml::Alignment::QNAME));
        let alignment = match align_node {
            None => Some(Alignment::default()),
            Some(n) => alignment_from_node(n),
        };
        // ADR-0039 P: a protection child with anything but `locked`/`hidden` is not expressible
        let protection = match xf.elements().find(|n| n.is(sml::Protection::QNAME)) {
            None => Some(Protection::default()),
            Some(n) => protection_from_node(n),
        };
        let mut flags = DeclaredFlags::default();
        if let (Some(f), Some(_)) = (font_node, &font) {
            flags.bold = font_flag(f, "b");
            flags.italic = font_flag(f, "i");
            flags.strike = font_flag(f, "strike");
            flags.outline = font_flag(f, "outline");
            flags.shadow = font_flag(f, "shadow");
            flags.condense = font_flag(f, "condense");
            flags.extend = font_flag(f, "extend");
        }
        if let (Some(n), Some(_)) = (align_node, &alignment) {
            flags.wrap_text = attr_flag(n, "wrapText");
            flags.shrink_to_fit = attr_flag(n, "shrinkToFit");
        }
        let num_fmt = id("numFmtId").and_then(|n| u32::try_from(n).ok()).and_then(|n| {
            let custom = table(QName::new(crate::SML_NS, "numFmts")).and_then(|t| {
                t.elements().find(|e| e.attr(QName::new("", "numFmtId")).and_then(|v| v.trim().parse().ok()) == Some(n))
            });
            match custom {
                Some(e) => e.attr(QName::new("", "formatCode")).map(str::to_owned),
                None => BUILTIN.iter().find(|(id, _)| *id == n).map(|(_, c)| (*c).to_owned()),
            }
        });
        Ok(CellStyleRead {
            num_fmt: group(num_fmt),
            font: group(font),
            fill: group(pick(sml::Fills::QNAME, "fillId").and_then(|n| fill_from_node(n).ok())),
            border: group(pick(sml::Borders::QNAME, "borderId").and_then(|n| border_from_node(n).ok())),
            alignment: group(alignment),
            protection: group(protection),
            flags,
        })
    }
}

// ADR-0039 N
impl Worksheet<'_> {
    /// The name of the `cellStyle` whose `xfId` is the `xfId` of the cell's `cellXfs` entry (the first
    /// such name); a cell with no stored element reads `cellXfs[0]`. `None` when no `cellStyle` names it.
    /// No index leaves this function.
    pub(crate) fn cell_style_name(&mut self, row: u32, col: u32) -> Result<Option<String>> {
        let index = self.effective_cell_style_index(row, col)?.unwrap_or(0);
        let wb = &mut *self.wb;
        let Some(part) = crate::registry::styles::styles_part(wb)? else { return Ok(None) };
        let root = wb.pkg.xml_part(&part)?.root();
        let table = |q: QName| root.elements().find(|n| n.is(q));
        let Some(xf) = table(sml::CellFormats::QNAME).and_then(|t| t.elements().nth(index as usize)) else { return Ok(None) };
        let xf_id = xf.attr(QName::new("", "xfId")).map_or(Some(0), |v| v.trim().parse::<u32>().ok());
        Ok(xf_id.and_then(|want| {
            table(sml::CellStyles::QNAME)?
                .elements()
                .filter(|e| e.is(sml::CellStyle::QNAME))
                .find(|e| e.attr(QName::new("", "xfId")).and_then(|v| v.trim().parse::<u32>().ok()) == Some(want))
                .and_then(|e| e.attr(QName::new("", "name")).map(str::to_owned))
        }))
    }
}

impl crate::Workbook {
    /// The names in `cellStyles`, in table order.
    pub(crate) fn named_style_names(&mut self) -> Result<Vec<String>> {
        let wb = self;
        let Some(part) = crate::registry::styles::styles_part(wb)? else { return Ok(Vec::new()) };
        let root = wb.pkg.xml_part(&part)?.root();
        Ok(root
            .elements()
            .find(|n| n.is(sml::CellStyles::QNAME))
            .into_iter()
            .flat_map(|t| t.elements().filter(|e| e.is(sml::CellStyle::QNAME)))
            .filter_map(|e| e.attr(QName::new("", "name")).map(str::to_owned))
            .collect())
    }
}
