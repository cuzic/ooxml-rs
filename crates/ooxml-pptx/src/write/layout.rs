//! Slide-layout editing (ADR-0036 §2).
//!
//! [`LayoutMut`] offers the slide creation operations that make sense on a
//! layout — fixed text boxes, shapes, pictures, tables, backgrounds —
//! sharing their implementation with [`SlideMut`] (the shape-tree code takes
//! a part, not a slide), plus [`LayoutMut::add_placeholder`] for
//! placeholders.

use core::fmt::NumBuffer;

use ooxml_core::{ElementSpec, LensMut, RawNode, XmlDocument};
use ooxml_schema::{dml, pml};

use super::add_shape::{fill_sp, insert_sp};
use super::picture::insert_picture;
use super::shape_properties::{validate_rect, write_box};
use super::slide_settings::set_background_on;
use super::table_add::insert_table;
use super::text_box::fill_text_box;
use super::{EditPart, Guard, ShapeMut, SheetId, TextBodyMut};
use crate::error::{Error, Result};
use crate::names::REL_SLIDE_LAYOUT;
use crate::refs::SlideRefs;
use crate::resolve::Rect;
use crate::slides::LayoutRef;

/// A slide layout opened for editing. Nothing is marked dirty until a
/// setter changes something.
#[derive(Debug)]
pub struct LayoutMut<'a> {
    pub(crate) doc: EditPart<'a>,
    pub(crate) info: LayoutRef,
    pub(crate) refs: SlideRefs,
    pub(crate) table_styles: Vec<String>,
    pub(crate) tables: &'a mut super::table::TableSession,
}

/// A placeholder kind for [`LayoutMut::add_placeholder`] (ADR-0036 §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderKind {
    /// `p:ph@type="title"` (no `idx`; slides match it by type).
    Title,
    /// `p:ph@type="body"`.
    Body,
    /// `p:ph@type="pic"`.
    Picture,
    /// `p:ph@type="chart"`.
    Chart,
    /// `p:ph@type="tbl"`.
    Table,
    /// `p:ph@type="media"`.
    Media,
    /// `p:ph@type="sldNum"`.
    SlideNumber,
}

impl PlaceholderKind {
    fn ph_type(self) -> &'static str {
        match self {
            PlaceholderKind::Title => "title",
            PlaceholderKind::Body => "body",
            PlaceholderKind::Picture => "pic",
            PlaceholderKind::Chart => "chart",
            PlaceholderKind::Table => "tbl",
            PlaceholderKind::Media => "media",
            PlaceholderKind::SlideNumber => "sldNum",
        }
    }

    fn base_name(self) -> &'static str {
        match self {
            PlaceholderKind::Title => "Title",
            PlaceholderKind::Body => "Text Placeholder",
            PlaceholderKind::Picture => "Picture Placeholder",
            PlaceholderKind::Chart => "Chart Placeholder",
            PlaceholderKind::Table => "Table Placeholder",
            PlaceholderKind::Media => "Media Placeholder",
            PlaceholderKind::SlideNumber => "Slide Number Placeholder",
        }
    }
}

fn walk<'a>(n: &'a RawNode, f: &mut impl FnMut(&'a RawNode)) {
    f(n);
    for c in n.elements() {
        walk(c, f);
    }
}

/// Every parsed `p:ph@idx` in the tree (resolve's rule: no trimming; a
/// missing or unparsable value is not a used idx).
fn placeholder_idxs(root: &RawNode) -> Vec<u32> {
    let mut out = Vec::new();
    walk(root, &mut |n| {
        if n.is(pml::PlaceholderShape::QNAME)
            && let Some(idx) = n
                .attr(pml::PlaceholderShape::ATTR_IDX)
                .and_then(|v| v.parse::<u32>().ok())
        {
            out.push(idx);
        }
    });
    out
}

impl<'a> LayoutMut<'a> {
    /// The layout's reference (master, part, name).
    pub fn info(&self) -> &LayoutRef {
        &self.info
    }

    /// The shape at `path` (from [`crate::ShapeRef::path`]).
    ///
    /// Errors: [`Error::ShapeNotFound`], [`Error::InsideAlternateContent`],
    /// [`Error::InvalidShapeId`].
    pub fn shape_mut(&mut self, path: &crate::ShapePath) -> Result<ShapeMut<'_>> {
        super::shape_mut_at(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            path,
        )
    }

    /// The shape with this `cNvPr@id` ([`Error::ShapeNotFound`],
    /// [`Error::AmbiguousShapeId`], [`Error::InsideAlternateContent`]).
    pub fn shape_mut_by_id(&mut self, id: u32) -> Result<ShapeMut<'_>> {
        super::shape_mut_by_id_in(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            id,
        )
    }

    /// Adds an unformatted text box at the front of this layout's z-order,
    /// as [`SlideMut::add_text_box`].
    pub fn add_text_box(&mut self, rect: Rect, text: &str) -> Result<ShapeMut<'_>> {
        validate_rect(rect)?;
        insert_sp(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            |shape, id| fill_text_box(shape, id, rect),
            |staged, body_path, id| {
                TextBodyMut::new(EditPart::Staged(staged), body_path, Guard::unlocked(id))
                    .set_text(text)
            },
        )
    }

    /// Adds an unformatted preset-geometry shape at the front of this
    /// layout's z-order, as [`SlideMut::add_shape`].
    pub fn add_shape(&mut self, rect: Rect, preset: dml::ShapeTypeValues) -> Result<ShapeMut<'_>> {
        validate_rect(rect)?;
        insert_sp(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            |shape, id| fill_sp(shape, id, &format!("Shape {}", id - 1), rect, preset, false, None),
            |_, _, _| Ok(()),
        )
    }

    /// Adds a picture at the front of this layout's z-order, as
    /// [`SlideMut::add_picture`].
    pub fn add_picture(&mut self, rect: Rect, bytes: &[u8]) -> Result<ShapeMut<'_>> {
        self.add_picture_with_options(rect, bytes, Default::default())
    }

    /// Adds a picture with clipping, cropping and an SVG source, as
    /// [`SlideMut::add_picture_with_options`].
    pub fn add_picture_with_options(&mut self, rect: Rect, bytes: &[u8], options: crate::PictureOptions<'_>) -> Result<ShapeMut<'_>> {
        insert_picture(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            rect,
            (bytes, options),
        )
    }

    /// Adds an unstyled table at the front of this layout's z-order, as
    /// [`SlideMut::add_table`].
    pub fn add_table(&mut self, rect: Rect, rows: usize, cols: usize) -> Result<ShapeMut<'_>> {
        insert_table(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            rect,
            rows,
            cols,
        )
    }

    /// Sets this layout's background (`p:cSld/p:bg/p:bgPr`), as
    /// [`SlideMut::set_background`].
    pub fn set_background(&mut self, bg: Option<super::SlideBackground>) -> Result<()> {
        set_background_on(&mut self.doc, bg)
    }

    /// Adds a placeholder of `kind` at `rect` (ADR-0036 §2): a `p:sp` with
    /// `p:nvPr/p:ph`, `a:xfrm` from `rect`, and a `p:txBody` for every kind.
    /// `Title` gets no `idx`; every other kind gets the smallest unused
    /// value ≥ 10 among the idx values of this layout, its master, and
    /// every slide that uses this layout. `name` defaults to
    /// `"{Kind} {id - 1}"`; `prompt` writes the text and
    /// `p:ph@hasCustomPrompt="1"`.
    ///
    /// Errors (nothing changed): [`Error::DuplicatePlaceholder`] (a second
    /// `Title`; an existing `ctrTitle` counts as a title),
    /// [`Error::InvalidXmlChar`] (`name`, `prompt`),
    /// [`Error::ValueOutOfRange`], [`Error::ShapeIdsExhausted`],
    /// [`Error::InsideAlternateContent`], [`Error::UnsupportedContent`].
    pub fn add_placeholder(
        &mut self,
        kind: PlaceholderKind,
        rect: Rect,
        name: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<ShapeMut<'_>> {
        validate_rect(rect)?;
        if let Some(name) = name
            && let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(name)
        {
            return Err(Error::InvalidXmlChar { ch, offset });
        }
        if let Some(prompt) = prompt
            && let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(prompt)
        {
            return Err(Error::InvalidXmlChar { ch, offset });
        }
        if kind == PlaceholderKind::Title {
            let mut duplicate = false;
            walk(self.doc.root(), &mut |n| {
                duplicate |= n.is(pml::PlaceholderShape::QNAME)
                    && matches!(
                        n.attr(pml::PlaceholderShape::ATTR_TYPE),
                        Some("title" | "ctrTitle")
                    );
            });
            if duplicate {
                return Err(Error::DuplicatePlaceholder);
            }
        }
        let idx = match kind {
            PlaceholderKind::Title => None,
            _ => Some(self.free_placeholder_idx()?),
        };
        let ph_type = kind.ph_type();
        let base = kind.base_name();
        let custom = prompt.is_some();
        // A slide-number placeholder holds a `slidenum` field, not an empty paragraph.
        let field = (kind == PlaceholderKind::SlideNumber).then(|| {
            let EditPart::Package { name, .. } = &self.doc else {
                unreachable!("layout creation always edits a package part");
            };
            (name.clone(), super::slide_number::field_ids(self.doc.root()))
        });
        insert_sp(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Layout,
            |shape, id| {
                let name = name.map_or_else(|| format!("{base} {}", id - 1), str::to_owned);
                let field = field.as_ref().map(|(part, old)| super::slide_number::field_id(part, id, old));
                fill_placeholder(shape, id, &name, rect, ph_type, idx, custom, field.as_deref())
            },
            |staged, body_path, id| match prompt {
                Some(prompt) => TextBodyMut::new(EditPart::Staged(staged), body_path, Guard::unlocked(id))
                    .set_text(prompt),
                None => Ok(()),
            },
        )
    }

    /// Adds this layout's slide-number placeholder at `rect`: `add_placeholder`
    /// with [`PlaceholderKind::SlideNumber`] (idx, name, `a:xfrm` as there),
    /// whose paragraph holds one `a:fld type="slidenum"` (cached text `‹#›`)
    /// so slides show their number and run formatting can be set on it.
    /// `add_placeholder(SlideNumber, ..)` writes the same field.
    ///
    /// Also refuses [`Error::SlideNumberExists`] when the layout already has
    /// a `sldNum` placeholder. Every refusal leaves the layout unchanged.
    pub fn add_slide_number(&mut self, rect: Rect) -> Result<ShapeMut<'_>> {
        let mut exists = false;
        walk(self.doc.root(), &mut |n| {
            exists |= n.is(pml::PlaceholderShape::QNAME)
                && n.attr(pml::PlaceholderShape::ATTR_TYPE) == Some("sldNum");
        });
        if exists {
            return Err(Error::SlideNumberExists);
        }
        self.add_placeholder(PlaceholderKind::SlideNumber, rect, None, None)
    }

    /// The smallest idx ≥ 10 unused by this layout, its master, and every
    /// slide that uses this layout (ADR-0036 §2).
    fn free_placeholder_idx(&mut self) -> Result<u32> {
        let EditPart::Package { package, name, slides, .. } = &mut self.doc else {
            unreachable!("layout creation always edits a package part");
        };
        let layout_part = name.clone();
        let master_part = self.info.master_part.clone();
        let mut used = placeholder_idxs(package.xml_part(&layout_part)?.root());
        used.extend(placeholder_idxs(package.xml_part(&master_part)?.root()));
        for entry in slides.iter() {
            let Some(slide_part) = entry.part.clone() else {
                continue;
            };
            let rels = package.relationships(&slide_part)?;
            let ours = rels.by_type(REL_SLIDE_LAYOUT).filter_map(|r| rels.resolve(r)).any(|t| {
                t == layout_part || package.part_name(&t) == Some(layout_part.as_str())
            });
            if !ours {
                continue;
            }
            // Fail closed: an unreadable slide could carry the idx we pick.
            let bytes = package.read_part(&slide_part)?;
            let doc = XmlDocument::parse_with(&bytes, &package.parse_options())?;
            used.extend(placeholder_idxs(doc.root()));
        }
        let mut idx = 10u32;
        while used.contains(&idx) {
            idx = idx.checked_add(1).ok_or_else(|| {
                Error::UnsupportedContent("no placeholder idx is left".into())
            })?;
        }
        Ok(idx)
    }
}

#[expect(clippy::too_many_arguments)]
fn fill_placeholder(
    shape: &mut LensMut<'_, pml::Shape>,
    id: u32,
    name: &str,
    rect: Rect,
    ph_type: &str,
    idx: Option<u32>,
    custom_prompt: bool,
    field: Option<&str>,
) -> Result<Vec<usize>> {
    let mut nonvisual = shape.insert::<pml::NonVisualShapeProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(pml::NonVisualDrawingProperties::ATTR_NAME, name)?;
    nonvisual
        .insert::<pml::NonVisualShapeDrawingProperties>()?
        .insert::<dml::ShapeLocks>()?
        .set_attr(dml::ShapeLocks::ATTR_NO_GRP, "1")?;
    let mut app = nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;
    let mut ph = app.insert::<pml::PlaceholderShape>()?;
    ph.set_attr(pml::PlaceholderShape::ATTR_TYPE, ph_type)?;
    if let Some(idx) = idx {
        ph.set_attr(pml::PlaceholderShape::ATTR_IDX, idx.format_into(&mut NumBuffer::new()))?;
    }
    if custom_prompt {
        ph.set_attr(pml::PlaceholderShape::ATTR_HAS_CUSTOM_PROMPT, "1")?;
    }

    let mut properties = shape.insert::<pml::ShapeProperties>()?;
    write_box::<_, dml::Offset, dml::Extents>(&mut properties.insert::<dml::Transform2D>()?, rect)?;

    let mut body = shape.insert::<pml::TextBody>()?;
    body.insert::<dml::BodyProperties>()?;
    body.insert::<dml::ListStyle>()?;
    let mut para = body.insert::<dml::Paragraph>()?;
    if let Some(field) = field {
        let mut fld = para.insert::<dml::Field>()?;
        fld.set_attr(dml::Field::ATTR_ID, field)?;
        fld.set_attr(dml::Field::ATTR_TYPE, "slidenum")?;
        // PowerPoint's cached text for a layout's number field.
        fld.insert::<dml::Text>()?.set_text("\u{2039}#\u{203a}")?;
    }
    Ok(body.path().to_vec())
}
