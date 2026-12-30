//! Explicit slide-number placeholder creation (ADR-0012 follow-up, #681).
//!
//! Unlike [`crate::Presentation::add_slide`], which keeps skipping `dt`,
//! `ftr` and `sldNum` (ADR-0012 Q5), this adds a `p:ph type="sldNum"`
//! shape on explicit request.

use core::fmt::NumBuffer;

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ElementSpec, LensMut, NsDecl, Package, RawNode, RegistryPlan, XmlDocument};
use ooxml_schema::{dml, pml};
use sha2::{Digest, Sha256};

use super::shape_properties::{validate_rect, write_box};
use super::{EditPart, Guard, ShapeMut, SheetId, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::{A_NS, REL_SLIDE_LAYOUT};
use crate::read::kind_of;
use crate::resolve::Rect;
use crate::slides::next_shape_id_in_part;

impl SlideMut<'_> {
    /// Adds a slide-number placeholder (`p:ph type="sldNum"`) at the front
    /// of this slide's z-order (ADR-0012 follow-up, #681).
    ///
    /// With `rect` the shape carries its own `a:xfrm`; with `None` its
    /// `p:spPr` stays empty so the position inherits from the layout (and
    /// master). The `p:ph` copies the layout's `sldNum` `idx` when it
    /// parses (resolve's rule: no trimming); otherwise the new `p:ph`
    /// omits `idx` so the match falls back to the placeholder type. When
    /// the layout has no `sldNum`, `Some` takes the smallest idx from 12
    /// up that neither the layout's nor the slide's placeholders use, and
    /// `None` is refused. The cached field text is this slide's number
    /// (position + 1).
    ///
    /// Errors include [`Error::SlideNumberExists`] (the slide already has
    /// one), [`Error::NoSlideNumberPlaceholder`] (`None` without a layout
    /// `sldNum`), [`Error::ValueOutOfRange`] for an invalid rectangle, and
    /// [`Error::ShapeIdsExhausted`]. An unreadable layout, a missing or
    /// ambiguous shape tree, or an indeterminate z-order also refuses
    /// before the slide changes.
    pub fn add_slide_number(&mut self, rect: Option<Rect>) -> Result<ShapeMut<'_>> {
        if let Some(rect) = rect {
            validate_rect(rect)?;
        }
        let mut staged = self.doc.clone();
        let EditPart::Package { package, name, .. } = &mut self.doc else {
            unreachable!("SlideMut always edits a package slide");
        };
        if has_slide_number(staged.root()) {
            return Err(Error::SlideNumberExists);
        }
        let placeholders = layout_placeholders(package, name)?.unwrap_or_default();
        let slide = placeholders_in(staged.root());
        let idx = match placeholders.iter().find(|(sld, _)| *sld) {
            Some((_, idx)) => *idx,
            None if rect.is_some() => Some(free_placeholder_idx(&placeholders, &slide)),
            None => return Err(Error::NoSlideNumberPlaceholder),
        };
        let id = next_shape_id_in_part(package, name)?;
        let field = field_id(name, id, &field_ids(staged.root()));
        let number = (self.info.index + 1).to_string();

        let root = staged.root();
        let csld = direct_child::<pml::CommonSlideData>(root)?;
        let tree =
            direct_child::<pml::ShapeTree>(node_at(root, &[csld]).expect("direct child exists"))?;
        let shape_path = {
            let mut tree = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
            let mut shape = tree.insert_with_ns::<pml::Shape>(&[NsDecl::new("a", A_NS)])?;
            fill_slide_number(&mut shape, id, idx, rect, &field, &number)?;
            shape.path().to_vec()
        };
        // The ranked append may place a new shape before an AC whose
        // interval covers both the shape and extension slots. A shape in
        // any such branch would still draw above the new placeholder.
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

        let mut plan = RegistryPlan::new(package);
        plan.stage_part(package, name, staged)?;
        package.apply(plan)?;

        Ok(ShapeMut {
            doc: self.doc.reborrow(),
            sheet: SheetId::Slide(self.info.slide_id),
            path: shape_path,
            guard: Guard::new(&self.refs, &[id]),
            styles: &self.table_styles,
            tables: &mut *self.tables,
        })
    }
}

fn walk<'a>(n: &'a RawNode, f: &mut impl FnMut(&'a RawNode)) {
    f(n);
    for c in n.elements() {
        walk(c, f);
    }
}

fn has_slide_number(root: &RawNode) -> bool {
    let mut found = false;
    walk(root, &mut |n| {
        found |= n.is(pml::PlaceholderShape::QNAME)
            && n.attr(pml::PlaceholderShape::ATTR_TYPE) == Some("sldNum");
    });
    found
}

/// One `p:ph`: (is `sldNum`, parsed `idx`); see [`placeholders_in`].
type Placeholder = (bool, Option<u32>);

/// Every `p:ph` in document order. The idx rule is resolve.rs `ph_of`'s:
/// parsed without trimming, and a missing or unparsable value reads as
/// `None`, never matched by idx. (Resolve reports a missing idx as
/// `Some(0)`; that 0 only meets the free search at 12 and up, i.e.
/// never, so it joins `None` here.)
fn placeholders_in(root: &RawNode) -> Vec<Placeholder> {
    let mut out = Vec::new();
    walk(root, &mut |n| {
        if n.is(pml::PlaceholderShape::QNAME) {
            let idx = n
                .attr(pml::PlaceholderShape::ATTR_IDX)
                .and_then(|v| v.parse().ok());
            out.push((n.attr(pml::PlaceholderShape::ATTR_TYPE) == Some("sldNum"), idx));
        }
    });
    out
}

/// The layout's placeholders in document order; `None` when the slide
/// names no layout part.
fn layout_placeholders(
    package: &Package,
    slide_part: &str,
) -> Result<Option<Vec<Placeholder>>> {
    let rels = package.relationships(slide_part)?;
    let Some(layout) = rels
        .by_type(REL_SLIDE_LAYOUT)
        .filter_map(|r| rels.resolve(r))
        .find(|p| package.contains(p))
    else {
        return Ok(None);
    };
    let doc = XmlDocument::parse_with(&package.read_part(&layout)?, &package.parse_options())?;
    Ok(Some(placeholders_in(doc.root())))
}

/// The smallest idx neither the layout's nor the slide's placeholders
/// use, from 12 up (PowerPoint's footer convention: `dt` 10, `ftr` 11,
/// `sldNum` 12).
fn free_placeholder_idx(layout: &[Placeholder], slide: &[Placeholder]) -> u32 {
    let mut idx = 12u32;
    while layout.iter().chain(slide).any(|(_, used)| *used == Some(idx)) {
        idx += 1;
    }
    idx
}

pub(super) fn field_ids(root: &RawNode) -> Vec<String> {
    let mut out = Vec::new();
    walk(root, &mut |n| {
        if n.is(dml::Field::QNAME)
            && let Some(id) = n.attr(dml::Field::ATTR_ID)
        {
            out.push(id.to_owned());
        }
    });
    out
}

/// A deterministic `a:fld@id` in uppercase, braced GUID form
/// (`table_style.rs`'s SHA-256 seed method): the slide part and the new
/// shape id seed the hash, existing field ids join the seed, and the
/// attempt counter retries past a collision.
pub(super) fn field_id(slide_part: &str, shape_id: u32, existing: &[String]) -> String {
    let mut seed = Sha256::new();
    let shape = shape_id.to_string();
    for value in [slide_part, shape.as_str()]
        .into_iter()
        .chain(existing.iter().map(String::as_str))
    {
        seed.update((value.len() as u64).to_be_bytes());
        seed.update(value.as_bytes());
    }
    (0u64..)
        .map(|attempt| {
            let mut hash = seed.clone();
            hash.update(attempt.to_be_bytes());
            let digest = hash.finalize();
            format!(
                "{{{:08X}-{:04X}-{:04X}-{:04X}-{:04X}{:08X}}}",
                u32::from_be_bytes(digest[0..4].try_into().unwrap()),
                u16::from_be_bytes(digest[4..6].try_into().unwrap()),
                u16::from_be_bytes(digest[6..8].try_into().unwrap()) & 0x0fff | 0x8000,
                u16::from_be_bytes(digest[8..10].try_into().unwrap()) & 0x3fff | 0x8000,
                u16::from_be_bytes(digest[10..12].try_into().unwrap()),
                u32::from_be_bytes(digest[12..16].try_into().unwrap()),
            )
        })
        .find(|id| !existing.iter().any(|old| old.trim().eq_ignore_ascii_case(id)))
        .expect("unbounded candidate sequence")
}

fn has_shape(node: &RawNode) -> bool {
    if node.is(MC_ALTERNATE_CONTENT) {
        node.elements().flat_map(RawNode::elements).any(has_shape)
    } else {
        kind_of(node).is_some()
    }
}

fn direct_child<E: ElementSpec>(node: &RawNode) -> Result<usize> {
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
        (Some((index, _)), None) => Ok(index),
        _ => Err(Error::UnsupportedContent(format!(
            "expected one {}",
            E::SDK_NAME
        ))),
    }
}

fn fill_slide_number(
    shape: &mut LensMut<'_, pml::Shape>,
    id: u32,
    idx: Option<u32>,
    rect: Option<Rect>,
    field: &str,
    number: &str,
) -> Result<()> {
    let mut nonvisual = shape.insert::<pml::NonVisualShapeProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_NAME,
        &format!("Slide Number Placeholder {}", id - 1),
    )?;
    nonvisual
        .insert::<pml::NonVisualShapeDrawingProperties>()?
        .insert::<dml::ShapeLocks>()?
        .set_attr(dml::ShapeLocks::ATTR_NO_GRP, "1")?;
    let mut app = nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;
    let mut ph = app.insert::<pml::PlaceholderShape>()?;
    ph.set_attr(pml::PlaceholderShape::ATTR_TYPE, "sldNum")?;
    ph.set_attr(pml::PlaceholderShape::ATTR_SZ, "quarter")?;
    if let Some(idx) = idx {
        ph.set_attr(pml::PlaceholderShape::ATTR_IDX, &idx.to_string())?;
    }

    let mut properties = shape.insert::<pml::ShapeProperties>()?;
    if let Some(rect) = rect {
        let mut xfrm = properties.insert::<dml::Transform2D>()?;
        write_box::<_, dml::Offset, dml::Extents>(&mut xfrm, rect)?;
    }

    let mut body = shape.insert::<pml::TextBody>()?;
    body.insert::<dml::BodyProperties>()?;
    body.insert::<dml::ListStyle>()?;
    let mut para = body.insert::<dml::Paragraph>()?;
    let mut fld = para.insert::<dml::Field>()?;
    fld.set_attr(dml::Field::ATTR_ID, field)?;
    fld.set_attr(dml::Field::ATTR_TYPE, "slidenum")?;
    fld.insert::<dml::Text>()?.set_text(number)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_idx_skips_used_from_twelve_up() {
        assert_eq!(free_placeholder_idx(&[], &[]), 12);
        assert_eq!(free_placeholder_idx(&[(false, None)], &[]), 12);
        assert_eq!(free_placeholder_idx(&[(false, Some(12))], &[]), 13);
        assert_eq!(free_placeholder_idx(&[], &[(false, Some(12))]), 13);
        assert_eq!(
            free_placeholder_idx(&[(false, Some(12))], &[(false, Some(13)), (false, Some(15))]),
            14
        );
    }

    #[test]
    fn field_id_is_a_deterministic_guid() {
        let shape = regex::Regex::new(
            r"^\{[0-9A-F]{8}-[0-9A-F]{4}-8[0-9A-F]{3}-[89AB][0-9A-F]{3}-[0-9A-F]{12}\}$",
        )
        .unwrap();
        let id = field_id("ppt/slides/slide1.xml", 5, &[]);
        assert!(shape.is_match(&id), "{id}");
        assert_eq!(id, field_id("ppt/slides/slide1.xml", 5, &[]));
        assert_ne!(id, field_id("ppt/slides/slide1.xml", 6, &[]));
        assert_ne!(id, field_id("ppt/slides/slide2.xml", 5, &[]));
        // A collision retries instead of reusing.
        let again = field_id("ppt/slides/slide1.xml", 5, std::slice::from_ref(&id));
        assert!(shape.is_match(&again), "{again}");
        assert_ne!(again, id);
    }
}
