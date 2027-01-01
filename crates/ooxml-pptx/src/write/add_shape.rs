//! Slide-local preset-shape creation (ADR-0012 §4.5, G3).
//!
//! [`SlideMut::add_shape`] inserts a `p:sp` with a preset geometry at the
//! front of the slide's z-order. Shape-id allocation, the shape-tree lookup,
//! the `mc:AlternateContent` z-order check and the single registry
//! transaction are shared with `add_text_box` through [`insert_sp`]; only
//! the fill differs ([`fill_sp`]).

use core::fmt::NumBuffer;

use ooxml_core::{ElementSpec, EnumType, LensMut, NsDecl, RegistryPlan, XmlDocument};
use ooxml_schema::{dml, pml};

use super::shape_properties::{validate_rect, write_box};
use super::text_box::{direct_child, has_shape};
use super::{EditPart, Guard, ShapeMut, SheetId, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::A_NS;
use crate::read::c_nv_pr_path;
use crate::refs::SlideRefs;
use crate::resolve::Rect;
use crate::slides::next_shape_id_in_part;

impl SlideMut<'_> {
    /// Adds an unformatted preset-geometry shape at the front of this
    /// slide's z-order (ADR-0012 §4.5). The rectangle is in EMU. The shape
    /// is a `p:sp` without `txBox`, named `"Shape {id - 1}"`, with an empty
    /// text body; format it with [`ShapeMut::set_fill`],
    /// [`ShapeMut::set_line`] and [`ShapeMut::set_shadow`].
    ///
    /// Errors include [`Error::ValueOutOfRange`](crate::Error::ValueOutOfRange)
    /// for an invalid rectangle and
    /// [`Error::ShapeIdsExhausted`](crate::Error::ShapeIdsExhausted). An
    /// unreadable comment part, a missing or ambiguous shape tree, or an
    /// indeterminate z-order also refuses before the slide changes.
    pub fn add_shape(&mut self, rect: Rect, preset: dml::ShapeTypeValues) -> Result<ShapeMut<'_>> {
        validate_rect(rect)?;
        insert_sp(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Slide(self.info.slide_id),
            |shape, id| fill_sp(shape, id, &format!("Shape {}", id - 1), rect, preset, false, None),
            |_, _, _| Ok(()),
        )
    }
}

/// Inserts one `p:sp` at the front of the slide's or layout's z-order: the
/// id allocation, shape-tree lookup, AlternateContent z-order check and
/// registry transaction shared by `add_text_box`, `add_shape` and
/// `LayoutMut::add_placeholder`. `fill` writes the new shape's children and
/// returns its `p:txBody` path; `after` runs on the staged document before
/// it is committed (initial text for text boxes).
pub(crate) fn insert_sp<'s>(
    doc: &'s mut EditPart<'_>,
    refs: &SlideRefs,
    styles: &'s [String],
    tables: &'s mut super::table::TableSession,
    sheet: SheetId,
    fill: impl for<'x> FnOnce(&mut LensMut<'x, pml::Shape>, u32) -> Result<Vec<usize>>,
    after: impl FnOnce(&mut XmlDocument, Vec<usize>, u32) -> Result<()>,
) -> Result<ShapeMut<'s>> {
    let mut staged = doc.clone();
    let EditPart::Package { package, name, .. } = &mut *doc else {
        unreachable!("shape creation always edits a package part");
    };
    let id = next_shape_id_in_part(package, name)?;

    let root = staged.root();
    let csld = direct_child::<pml::CommonSlideData>(root)?;
    let tree =
        direct_child::<pml::ShapeTree>(node_at(root, &[csld]).expect("direct child exists"))?;
    let (shape_path, body_path) = {
        let mut tree = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
        let mut shape = tree.insert_with_ns::<pml::Shape>(&[NsDecl::new("a", A_NS)])?;
        let body_path = fill(&mut shape, id)?;
        (shape.path().to_vec(), body_path)
    };
    // The ranked append may place a new shape before an AC whose
    // interval covers both the shape and extension slots. A shape in
    // any such branch would still draw above the new shape.
    let following = &node_at(staged.root(), &[csld, tree])
        .expect("shape tree exists")
        .children()[shape_path[2] + 1..];
    if following
        .iter()
        .filter_map(|item| item.as_element())
        .any(has_shape)
    {
        return Err(ooxml_core::Error::UnresolvedSibling(pml::ShapeTree::QNAME).into());
    }

    after(&mut staged, body_path, id)?;

    let mut plan = RegistryPlan::new(package);
    plan.stage_part(package, name, staged)?;
    package.apply(plan)?;

    Ok(ShapeMut {
        doc: doc.reborrow(),
        sheet,
        path: shape_path,
        guard: Guard::new(refs, &[id]),
        styles,
        tables,
    })
}

/// Fills a new `p:sp` (`p:nvSpPr`, `p:spPr` with `a:xfrm` and one
/// `a:prstGeom`, `p:txBody`) and returns the text-body path. `tx_box` writes
/// `txBox="1"`; `body_wrap` writes `a:bodyPr@wrap`.
pub(crate) fn fill_sp(
    shape: &mut LensMut<'_, pml::Shape>,
    id: u32,
    name: &str,
    rect: Rect,
    preset: dml::ShapeTypeValues,
    tx_box: bool,
    body_wrap: Option<&str>,
) -> Result<Vec<usize>> {
    let mut nonvisual = shape.insert::<pml::NonVisualShapeProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(pml::NonVisualDrawingProperties::ATTR_NAME, name)?;
    let mut drawing = nonvisual.insert::<pml::NonVisualShapeDrawingProperties>()?;
    if tx_box {
        drawing.set_attr(pml::NonVisualShapeDrawingProperties::ATTR_TX_BOX, "1")?;
    }
    nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;

    let mut properties = shape.insert::<pml::ShapeProperties>()?;
    write_box::<_, dml::Offset, dml::Extents>(&mut properties.insert::<dml::Transform2D>()?, rect)?;
    let mut geometry = properties.insert::<dml::PresetGeometry>()?;
    geometry.set_attr(dml::PresetGeometry::ATTR_PRST, preset.as_str())?;
    geometry.insert::<dml::AdjustValueList>()?;

    let mut body = shape.insert::<pml::TextBody>()?;
    let mut body_pr = body.insert::<dml::BodyProperties>()?;
    if let Some(wrap) = body_wrap {
        body_pr.set_attr(dml::BodyProperties::ATTR_WRAP, wrap)?;
    }
    body.insert::<dml::ListStyle>()?;
    body.insert::<dml::Paragraph>()?;
    Ok(body.path().to_vec())
}

impl ShapeMut<'_> {
    /// Sets the shape's name (`cNvPr@name`), on any kind of shape. A
    /// character XML 1.0 does not allow is
    /// [`Error::InvalidXmlChar`](crate::Error::InvalidXmlChar); nothing
    /// changes then.
    pub fn set_name(&mut self, name: &str) -> Result<()> {
        if let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(name) {
            return Err(Error::InvalidXmlChar { ch, offset });
        }
        let mut path = self.path.clone();
        path.extend(c_nv_pr_path(self.node()).ok_or(Error::InvalidShapeId)?);
        let node = node_at(self.doc.root(), &path).ok_or(Error::InvalidShapeId)?;
        if !node.is(pml::NonVisualDrawingProperties::QNAME) {
            return Err(Error::UnsupportedContent("non-PresentationML cNvPr".into()));
        }
        if node.attr(pml::NonVisualDrawingProperties::ATTR_NAME) == Some(name) {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        staged
            .lens_mut_at::<pml::NonVisualDrawingProperties>(&path)?
            .set_attr(pml::NonVisualDrawingProperties::ATTR_NAME, name)?;
        if staged.is_dirty() {
            *self.doc = staged;
        }
        Ok(())
    }
}

impl ShapeMut<'_> {
    /// Moves this shape to the front of the z-order: after every other
    /// shape of its `p:spTree`, where [`SlideMut::add_shape`] puts a new
    /// shape (ADR-0012 §4.5). The shape's bytes move unchanged; its id,
    /// name and references stay. A shape already in front is left as is.
    ///
    /// Errors (nothing changes): [`Error::UnsupportedContent`] for a shape
    /// that is not a direct child of `p:spTree` (a group member); `UnresolvedSibling` when an `mc:AlternateContent`
    /// holding a shape would still follow it (its branches draw above).
    pub fn bring_to_front(&mut self) -> Result<()> {
        let [csld, tree, index] = self.path[..] else {
            return Err(Error::UnsupportedContent("z-order of a shape that is not a direct child of p:spTree".into()));
        };
        let later = |doc: &XmlDocument, index: usize| {
            node_at(doc.root(), &[csld, tree]).expect("shape tree exists").children()[index + 1..]
                .iter()
                .filter_map(|item| item.as_element())
                .any(has_shape)
        };
        if !later(&self.doc, index) {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        macro_rules! move_as {
            ($($t:ty),*) => {{
                let node = node_at(staged.root(), &self.path).expect("checked in shape_mut");
                $(if node.is(<$t>::QNAME) {
                    let source = ooxml_core::Lens::<$t>::at(staged.root(), &self.path)?.move_source();
                    let mut parent = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
                    let moved = parent.move_in::<$t>(&source)?;
                    moved.path()[2]
                } else)* {
                    return Err(Error::UnsupportedContent(format!("z-order of {}", node.name().display())));
                }
            }};
        }
        let index = move_as!(pml::Shape, pml::Picture, pml::GraphicFrame, pml::GroupShape, pml::ConnectionShape, pml::ContentPart);
        if later(&staged, index) {
            return Err(ooxml_core::Error::UnresolvedSibling(pml::ShapeTree::QNAME).into());
        }
        *self.doc = staged;
        self.path[2] = index;
        Ok(())
    }
}
