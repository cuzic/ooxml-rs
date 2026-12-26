//! Slide-local text-box creation (ADR-0012 §4.5).

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ElementSpec, LensMut, RawNode};
use ooxml_schema::{dml, pml};

use super::add_shape::{fill_sp, insert_sp};
use super::shape_properties::validate_rect;
use super::{EditPart, Guard, ShapeMut, SheetId, SlideMut, TextBodyMut};
use crate::error::{Error, Result};
use crate::read::kind_of;
use crate::resolve::Rect;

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
        insert_sp(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Slide(self.info.slide_id),
            |shape, id| fill_text_box(shape, id, rect),
            |staged, body_path, id| {
                // The reserved id cannot refer to existing content, so initial text
                // creation is safe even when an opaque comment locks later edits.
                TextBodyMut::new(EditPart::Staged(staged), body_path, Guard::unlocked(id))
                    .set_text(text)
            },
        )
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

pub(crate) fn fill_text_box(shape: &mut LensMut<'_, pml::Shape>, id: u32, rect: Rect) -> Result<Vec<usize>> {
    fill_sp(
        shape,
        id,
        &format!("TextBox {}", id - 1),
        rect,
        dml::ShapeTypeValues::Rectangle,
        true,
        Some("none"),
    )
}
