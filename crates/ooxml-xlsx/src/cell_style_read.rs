//! ADR-0039 G-R1: a cell's style read per group, as written in `cellXfs`
//! (`xfId` ignored), with no `xf` index in the result (ADR-0024 F12).

use ooxml_core::{ElementSpec, QName, RawNode};
use ooxml_schema::sml;

use crate::error::Result;
use crate::registry::format::{Alignment, Border, Fill, Font};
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
    /// The number format code; `"General"` for id 0 or an id without a code.
    pub num_fmt: String,
    /// The font as written: absent `name`/`sz` stay absent.
    pub font: GroupRead<DeclaredFont>,
    /// The fill (`Fill::NoFill` for the default fill).
    pub fill: GroupRead<Fill>,
    /// The border.
    pub border: GroupRead<Border>,
    /// The alignment (`Alignment::default()` without an `alignment` child).
    pub alignment: GroupRead<Alignment>,
}

fn group<T>(value: Option<T>) -> GroupRead<T> {
    value.map_or(GroupRead::NotExpressible, GroupRead::Value)
}

fn alignment_from_node(node: &RawNode) -> Option<Alignment> {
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

impl Worksheet<'_> {
    /// The cell's style per group; `None` for a missing cell.
    pub(crate) fn cell_style_read(&mut self, row: u32, col: u32) -> Result<Option<CellStyleRead>> {
        let Some(index) = self.effective_cell_style_index(row, col)? else { return Ok(None) };
        let num_fmt = self.number_format_for_style(index, None)?.unwrap_or_else(|| "General".into());
        let wb = &mut *self.wb;
        let Some(part) = crate::registry::styles::styles_part(wb)? else {
            let blank = Font { color: None, family: None, scheme: None, name: String::new(), ..Font::default() };
            return Ok(Some(CellStyleRead {
                num_fmt,
                font: GroupRead::Value(DeclaredFont { font: blank, fields: 0 }),
                fill: GroupRead::Value(Fill::NoFill),
                border: GroupRead::Value(Border::default()),
                alignment: GroupRead::Value(Alignment::default()),
            }));
        };
        let doc = wb.pkg.xml_part(&part)?;
        let root = doc.root();
        let table = |q: QName| root.elements().find(|n| n.is(q));
        let xf = table(sml::CellFormats::QNAME).and_then(|t| t.elements().nth(index as usize));
        // an id that is absent is 0; one that does not parse is not expressible
        let id = |name: &'static str| match xf.and_then(|x| x.attr(QName::new("", name))) {
            None => Some(0),
            Some(v) => v.trim().parse::<usize>().ok(),
        };
        let pick = |q: QName, name: &'static str| table(q).and_then(|t| t.elements().nth(id(name)?));
        Ok(Some(CellStyleRead {
            num_fmt,
            font: group(pick(sml::Fonts::QNAME, "fontId").and_then(declared_font_from_node)),
            fill: group(pick(sml::Fills::QNAME, "fillId").and_then(|n| fill_from_node(n).ok())),
            border: group(pick(sml::Borders::QNAME, "borderId").and_then(|n| border_from_node(n).ok())),
            alignment: group(match xf.and_then(|x| x.elements().find(|n| n.is(sml::Alignment::QNAME))) {
                None => Some(Alignment::default()),
                Some(n) => alignment_from_node(n),
            }),
        }))
    }
}
