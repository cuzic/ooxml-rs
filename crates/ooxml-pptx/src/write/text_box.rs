//! Slide-local text-box creation (ADR-0012 §4.5).

use core::fmt::NumBuffer;

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ElementSpec, LensMut, NsDecl, RawNode, RegistryPlan};
use ooxml_schema::{dml, pml};

use super::shape_properties::{validate_rect, write_box};
use super::{EditPart, Guard, ShapeMut, SlideMut, TextBodyMut, node_at};
use crate::error::{Error, Result};
use crate::names::A_NS;
use crate::read::kind_of;
use crate::resolve::Rect;
use crate::slides::next_shape_id_in_part;

impl SlideMut<'_> {
    /// Adds an unformatted text box at the front of this slide's z-order
    /// (ADR-0012 §4.5). The rectangle is in EMU and the text follows
    /// [`TextBodyMut::set_text`].
    ///
    /// Errors include [`Error::ValueOutOfRange`] for an invalid rectangle,
    /// [`Error::InvalidXmlChar`] for invalid text, and
    /// [`Error::ShapeIdsExhausted`]. An unreadable comment part, a missing
    /// or ambiguous shape tree, or an indeterminate z-order also refuses
    /// before the slide changes.
    pub fn add_text_box(&mut self, rect: Rect, text: &str) -> Result<ShapeMut<'_>> {
        validate_rect(rect)?;
        let mut staged = self.doc.clone();
        let EditPart::Package { package, name, .. } = &mut self.doc else {
            unreachable!("SlideMut always edits a package slide");
        };
        let id = next_shape_id_in_part(package, name)?;

        let root = staged.root();
        let csld = direct_child::<pml::CommonSlideData>(root)?;
        let tree =
            direct_child::<pml::ShapeTree>(node_at(root, &[csld]).expect("direct child exists"))?;
        let (shape_path, body_path) = {
            let mut tree = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
            let mut shape = tree.insert_with_ns::<pml::Shape>(&[NsDecl::new("a", A_NS)])?;
            let body_path = fill_text_box(&mut shape, id, rect)?;
            (shape.path().to_vec(), body_path)
        };
        // The ranked append may place a new shape before an AC whose
        // interval covers both the shape and extension slots. A shape in
        // any such branch would still draw above the new text box.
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

        // The reserved id cannot refer to existing content, so initial text
        // creation is safe even when an opaque comment locks later edits.
        TextBodyMut::new(
            EditPart::Staged(&mut staged),
            body_path,
            Guard::unlocked(id),
        )
        .set_text(text)?;

        let mut plan = RegistryPlan::new(package);
        plan.stage_part(package, name, staged)?;
        package.apply(plan)?;

        Ok(ShapeMut {
            doc: self.doc.reborrow(),
            slide_id: self.info.slide_id,
            path: shape_path,
            guard: Guard::new(&self.refs, &[id]),
            styles: &self.table_styles,
            tables: &mut *self.tables,
        })
    }
}

pub(crate) fn has_shape(node: &RawNode) -> bool {
    if node.is(MC_ALTERNATE_CONTENT) {
        node.elements().flat_map(RawNode::elements).any(has_shape)
    } else {
        kind_of(node).is_some()
    }
}

pub(crate) fn direct_child<E: ElementSpec>(node: &RawNode) -> Result<usize> {
    direct_child_opt::<E>(node)?.ok_or_else(|| {
        Error::UnsupportedContent(format!("expected one {}", E::SDK_NAME))
    })
}

/// As [`direct_child`], but a missing child is `Ok(None)` instead of an
/// error (for optional children like `p:bg`).
pub(crate) fn direct_child_opt<E: ElementSpec>(node: &RawNode) -> Result<Option<usize>> {
    fn wraps<E: ElementSpec>(node: &RawNode) -> bool {
        node.elements()
            .any(|child| child.is(E::QNAME) || wraps::<E>(child))
    }

    if node
        .elements()
        .any(|child| child.is(MC_ALTERNATE_CONTENT) && wraps::<E>(child))
    {
        return Err(Error::InsideAlternateContent);
    }
    let mut matches = node
        .children()
        .iter()
        .enumerate()
        .filter(|(_, item)| item.as_element().is_some_and(|child| child.is(E::QNAME)));
    match (matches.next(), matches.next()) {
        (Some((index, _)), None) => Ok(Some(index)),
        (None, None) => Ok(None),
        _ => Err(Error::UnsupportedContent(format!(
            "expected one {}",
            E::SDK_NAME
        ))),
    }
}

fn fill_text_box(shape: &mut LensMut<'_, pml::Shape>, id: u32, rect: Rect) -> Result<Vec<usize>> {
    let mut nonvisual = shape.insert::<pml::NonVisualShapeProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_NAME,
        &format!("TextBox {}", id - 1),
    )?;
    nonvisual
        .insert::<pml::NonVisualShapeDrawingProperties>()?
        .set_attr(pml::NonVisualShapeDrawingProperties::ATTR_TX_BOX, "1")?;
    nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;

    let mut properties = shape.insert::<pml::ShapeProperties>()?;
    write_box::<_, dml::Offset, dml::Extents>(&mut properties.insert::<dml::Transform2D>()?, rect)?;
    let mut geometry = properties.insert::<dml::PresetGeometry>()?;
    geometry.set_attr(dml::PresetGeometry::ATTR_PRST, "rect")?;
    geometry.insert::<dml::AdjustValueList>()?;

    let mut body = shape.insert::<pml::TextBody>()?;
    body.insert::<dml::BodyProperties>()?
        .set_attr(dml::BodyProperties::ATTR_WRAP, "none")?;
    body.insert::<dml::ListStyle>()?;
    body.insert::<dml::Paragraph>()?;
    Ok(body.path().to_vec())
}
