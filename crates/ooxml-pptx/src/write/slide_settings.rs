//! Slide-level settings (G6): background and visibility.
//!
//! `set_background` writes `p:cSld/p:bg/p:bgPr` (a solid fill or a picture
//! fill, always followed by an empty `a:effectLst`); `None` removes `p:bg`
//! so the slide inherits its background again. Picture backgrounds reuse
//! `add_picture`'s media handling ([`ensure_image_media`]); a replaced or
//! removed picture background drops its `image` relationship when nothing
//! else uses it, and an orphaned media part goes with it (ADR-0012 §6, like
//! `delete_slide`). `set_hidden` flips `p:sld@show` and adjusts `app.xml`
//! `HiddenSlides` in the same plan. Like every Phase 2 operation both are
//! one registry transaction: a refusal leaves the package byte-identical.

use ooxml_core::{ElementSpec, LensMut, NsDecl, Package, RawNode, RegistryPlan};
use ooxml_schema::{dml, pml};

use super::picture::{ensure_image_media, sniff};
use super::text_box::{direct_child, direct_child_opt};
use super::{ColorSpec, EditPart, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::{A_NS, R_NS, REL_IMAGE};
use crate::slides::{Counts, app_with_counts, is_hidden};

/// A slide background: one solid DrawingML colour, or a picture.
#[derive(Clone, Debug, PartialEq)]
pub enum SlideBackground {
    /// `a:solidFill` (the colours of [`ShapeFill::Solid`](super::ShapeFill::Solid)).
    Solid(ColorSpec),
    /// `a:blipFill` with `a:stretch/a:fillRect`; PNG, JPEG or GIF bytes.
    Picture(Vec<u8>),
}

/// The `r:embed` of the slide's background picture, if the tree has
/// `p:bg/p:bgPr/a:blipFill/a:blip` with one.
fn old_background_embed(csld: &RawNode) -> Option<String> {
    let bg = csld.elements().find(|e| e.is(pml::Background::QNAME))?;
    let props = bg.elements().find(|e| e.is(pml::BackgroundProperties::QNAME))?;
    let fill = props.elements().find(|e| e.is(dml::ABlipFill::QNAME))?;
    let blip = fill.elements().find(|e| e.is(dml::Blip::QNAME))?;
    blip.attr(dml::Blip::ATTR_R_EMBED).map(str::to_owned)
}

/// Whether any attribute of the tree (any namespace, like the core's
/// reference scan) carries `rid`.
fn refers_to(root: &RawNode, rid: &str) -> bool {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.attrs().iter().any(|a| a.value().trim() == rid) {
            return true;
        }
        stack.extend(n.elements());
    }
    false
}

/// Drops the `image` relationship `rid` of `slide` and its target part when
/// nothing references it any more (ADR-0012 §6: media goes only when
/// unreferenced, like `delete_slide`). A relationship that is gone, of
/// another type, or dangling is left alone. The caller checks the staged
/// slide no longer names `rid`.
fn remove_unused_image_rel(plan: &mut RegistryPlan, package: &Package, slide: &str, rid: &str) -> Result<()> {
    let rels = package.relationships(slide)?;
    let Some(rel) = rels.by_id(rid) else {
        return Ok(());
    };
    if rel.rel_type != REL_IMAGE {
        return Ok(());
    }
    let target = rels.resolve(rel).and_then(|t| package.part_name(&t).map(str::to_owned));
    plan.remove_relationship(package, Some(slide), rid, &[REL_IMAGE])?;
    if let Some(target) = target
        && package.contains(&target)
        && plan.incoming_relationships(package, &target)?.is_empty()
    {
        plan.remove_parts(package, &[target.as_str()], &[REL_IMAGE])?;
    }
    Ok(())
}

fn fill_background(props: &mut LensMut<'_, pml::BackgroundProperties>, bg: &SlideBackground, rid: Option<&str>) -> Result<()> {
    match bg {
        SlideBackground::Solid(color) => {
            color.write(&mut props.insert::<dml::SolidFill>()?)?;
        }
        SlideBackground::Picture(_) => {
            let mut fill = props.insert::<dml::ABlipFill>()?;
            fill.insert::<dml::Blip>()?
                .set_attr(dml::Blip::ATTR_R_EMBED, rid.expect("a picture background plans its relationship"))?;
            fill.insert::<dml::Stretch>()?.insert::<dml::FillRectangle>()?;
        }
    }
    props.insert::<dml::EffectList>()?;
    Ok(())
}

/// Sets the background of a slide or layout part (`p:cSld/p:bg/p:bgPr`).
/// Shared by [`SlideMut::set_background`] and [`LayoutMut::set_background`].
pub(crate) fn set_background_on(doc: &mut EditPart<'_>, bg: Option<SlideBackground>) -> Result<()> {
    if let Some(SlideBackground::Solid(color)) = &bg {
        color.validate()?;
    }
    let info = match &bg {
        Some(SlideBackground::Picture(bytes)) => Some(sniff(bytes).ok_or(Error::UnsupportedImage)?),
        _ => None,
    };

    let mut staged = doc.clone();
    let before = doc.serialize();
    let EditPart::Package { package, name, .. } = &mut *doc else {
        unreachable!("background edits always target a package part");
    };
    let root = staged.root();
    let csld = direct_child::<pml::CommonSlideData>(root)?;
    let old_embed = old_background_embed(node_at(root, &[csld]).expect("direct child exists"));

    let mut plan = RegistryPlan::new(package);
    let rid = match (&bg, info) {
        (Some(SlideBackground::Picture(bytes)), Some(info)) => {
            Some(ensure_image_media(&mut plan, package, name, &info, bytes)?.1)
        }
        _ => None,
    };
    {
        let mut csld = staged.lens_mut_at::<pml::CommonSlideData>(&[csld])?;
        if let Some(at) = direct_child_opt::<pml::Background>(csld.node())? {
            csld.remove_at(at);
        }
        if let Some(bg) = &bg {
            let mut new = csld
                .insert_with_ns::<pml::Background>(&[NsDecl::new("a", A_NS), NsDecl::new("r", R_NS)])?;
            let mut props = new.insert::<pml::BackgroundProperties>()?;
            fill_background(&mut props, bg, rid.as_deref())?;
        }
    }
    if staged.serialize() == before {
        return Ok(());
    }
    let drop_old = match &old_embed {
        Some(old) => !refers_to(staged.root(), old),
        None => false,
    };
    plan.stage_part(package, name, staged)?;
    if drop_old {
        let old = old_embed.as_deref().expect("drop_old implies an old embed");
        remove_unused_image_rel(&mut plan, package, name, old)?;
    }
    package.apply(plan)?;
    Ok(())
}

impl SlideMut<'_> {
    /// Sets this slide's background (`p:cSld/p:bg/p:bgPr`): a solid fill or
    /// a picture fill (`a:stretch/a:fillRect`), always followed by an empty
    /// `a:effectLst`. `None` removes `p:bg` so the slide inherits its
    /// background again. An existing `p:bg` (including a `p:bgRef`) is
    /// replaced.
    ///
    /// Picture bytes reuse one media part across slides and with
    /// [`SlideMut::add_picture`]; an existing `image` relationship of this
    /// slide to it is reused too. A replaced or removed picture background
    /// drops its `image` relationship when nothing else uses it, and an
    /// orphaned media part goes with it (ADR-0012 §6, like `delete_slide`).
    ///
    /// Errors (nothing changed): [`Error::UnsupportedImage`],
    /// [`Error::InvalidSchemeColor`] and [`Error::ValueOutOfRange`] (a solid
    /// colour), [`Error::InsideAlternateContent`], [`Error::UnsupportedContent`].
    pub fn set_background(&mut self, bg: Option<SlideBackground>) -> Result<()> {
        set_background_on(&mut self.doc, bg)
    }

    /// Hides the slide (`p:sld@show="0"`) or shows it again (removing the
    /// attribute), adjusting `app.xml` `HiddenSlides` in the same plan when
    /// present (ADR-0012 §7; never created, an unreadable `app.xml` left
    /// untouched). Showing an already visible slide, or hiding an already
    /// hidden one, changes nothing.
    pub fn set_hidden(&mut self, hidden: bool) -> Result<()> {
        if is_hidden(self.doc.root()) == hidden {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let EditPart::Package { package, name, .. } = &mut self.doc else {
            unreachable!("SlideMut always edits a package slide");
        };
        {
            let mut root = staged.lens_mut::<pml::Slide>()?;
            if hidden {
                root.set_attr(pml::Slide::ATTR_SHOW, "0")?;
            } else {
                root.remove_attr(pml::Slide::ATTR_SHOW)?;
            }
        }
        let mut plan = RegistryPlan::new(package);
        plan.stage_part(package, name, staged)?;
        if let Some((app, doc)) = app_with_counts(
            package,
            Counts { hidden: if hidden { 1 } else { -1 }, ..Counts::default() },
        )? {
            plan.stage_part(package, &app, doc)?;
        }
        package.apply(plan)?;
        Ok(())
    }
}
