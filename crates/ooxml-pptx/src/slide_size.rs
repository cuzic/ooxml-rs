//! Slide size (ADR-0035): sized creation and `set_slide_size`.
//!
//! New decks are built from the embedded template at any size: the
//! template's master and layouts are scaled per axis at creation time,
//! and the notes master's slide image is refitted to the new aspect
//! ratio ([`crate::slides::notes`] `fit`). Existing decks only get
//! `p:sldSz` rewritten; their content keeps its absolute positions.

use ooxml_core::{
    AttrSpec, ChildOf, Content, ElementSpec, Package, QName, RawNode, SimpleType, XmlDocument,
};
use ooxml_schema::{dml, pml};

use crate::deck::{a, child, p, un};
use crate::error::{Error, Result};
use crate::names::{REL_EXTENDED_PROPERTIES, R_NS};

/// The template's size in EMU: 12,192,000 × 6,858,000 (16:9).
pub(crate) const DEFAULT_SLIDE_SIZE: (i64, i64) = (12_192_000, 6_858_000);
/// `ST_SlideSizeCoordinate` bounds (ECMA-376 Part 1).
pub(crate) const MIN_SLIDE_SIZE: i64 = 914_400;
pub(crate) const MAX_SLIDE_SIZE: i64 = 51_206_400;

/// `ST_SlideSizeCoordinate` range check (ADR-0035 §3).
pub(crate) fn check_range(cx: i64, cy: i64) -> Result<()> {
    if !(MIN_SLIDE_SIZE..=MAX_SLIDE_SIZE).contains(&cx) {
        return Err(Error::ValueOutOfRange { what: "sldSz@cx" });
    }
    if !(MIN_SLIDE_SIZE..=MAX_SLIDE_SIZE).contains(&cy) {
        return Err(Error::ValueOutOfRange { what: "sldSz@cy" });
    }
    Ok(())
}

/// `round(value · target / original)`, half an EMU up (the template's
/// coordinates are nonnegative, as in [`crate::slides::notes`] `scale`).
fn scaled(value: i64, target: i64, original: i64) -> i64 {
    ((i128::from(value) * i128::from(target) + i128::from(original) / 2) / i128::from(original))
        as i64
}

fn coordinate(node: &RawNode, attr: &'static str, part: &str) -> Result<i64> {
    node.attr(un(attr))
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or_else(|| {
            Error::UnsupportedContent(format!(
                "template {part} has a non-numeric transform coordinate"
            ))
        })
}

fn set_coordinate<E: ElementSpec>(
    node: &mut ooxml_core::LensMut<'_, E>,
    attr: &'static str,
    value: i64,
) -> Result<()> {
    let mut buf = core::fmt::NumBuffer::new();
    node.set_attr(un(attr), value.format_into(&mut buf))?;
    Ok(())
}

/// One of the four DrawingML transform elements (ADR-0035 §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum XfrmKind {
    Off,
    Ext,
    ChildOff,
    ChildExt,
}

fn xfrm_kind(node: &RawNode) -> Option<XfrmKind> {
    if node.is(a("off")) {
        Some(XfrmKind::Off)
    } else if node.is(a("ext")) {
        Some(XfrmKind::Ext)
    } else if node.is(a("chOff")) {
        Some(XfrmKind::ChildOff)
    } else if node.is(a("chExt")) {
        Some(XfrmKind::ChildExt)
    } else {
        None
    }
}

fn collect_xfrm(node: &RawNode, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, XfrmKind)>) {
    for (i, child) in node.indexed_elements() {
        path.push(i);
        if let Some(kind) = xfrm_kind(child) {
            out.push((path.clone(), kind));
        }
        collect_xfrm(child, path, out);
        path.pop();
    }
}

/// Scales every `a:off`/`a:ext`/`a:chOff`/`a:chExt` of one template part
/// per axis from [`DEFAULT_SLIDE_SIZE`] to `new` (ADR-0035 §1). Anything
/// else — font sizes, line widths, insets — is untouched.
fn scale_part(doc: &mut XmlDocument, part: &str, new: (i64, i64)) -> Result<()> {
    let mut hits = Vec::new();
    collect_xfrm(doc.root(), &mut Vec::new(), &mut hits);
    for (path, kind) in hits {
        let (w, h) = (new.0, new.1);
        let (ow, oh) = DEFAULT_SLIDE_SIZE;
        match kind {
            XfrmKind::Off => {
                let mut off = doc.lens_mut_at::<dml::Offset>(&path)?;
                let x = coordinate(off.node(), "x", part)?;
                let y = coordinate(off.node(), "y", part)?;
                set_coordinate(&mut off, "x", scaled(x, w, ow))?;
                set_coordinate(&mut off, "y", scaled(y, h, oh))?;
            }
            XfrmKind::Ext => {
                let mut ext = doc.lens_mut_at::<dml::Extents>(&path)?;
                let cx = coordinate(ext.node(), "cx", part)?;
                let cy = coordinate(ext.node(), "cy", part)?;
                set_coordinate(&mut ext, "cx", scaled(cx, w, ow))?;
                set_coordinate(&mut ext, "cy", scaled(cy, h, oh))?;
            }
            XfrmKind::ChildOff => {
                let mut off = doc.lens_mut_at::<dml::ChildOffset>(&path)?;
                let x = coordinate(off.node(), "x", part)?;
                let y = coordinate(off.node(), "y", part)?;
                set_coordinate(&mut off, "x", scaled(x, w, ow))?;
                set_coordinate(&mut off, "y", scaled(y, h, oh))?;
            }
            XfrmKind::ChildExt => {
                let mut ext = doc.lens_mut_at::<dml::ChildExtents>(&path)?;
                let cx = coordinate(ext.node(), "cx", part)?;
                let cy = coordinate(ext.node(), "cy", part)?;
                set_coordinate(&mut ext, "cx", scaled(cx, w, ow))?;
                set_coordinate(&mut ext, "cy", scaled(cy, h, oh))?;
            }
        }
    }
    Ok(())
}

/// `ap:PresentationFormat` (extended properties). The template always
/// carries it; there is no generated spec, so this minimal one covers the
/// text write only.
enum PresentationFormat {}
impl ElementSpec for PresentationFormat {
    const QNAME: QName = QName::new(pml::NS_AP, "PresentationFormat");
    const SDK_NAME: &'static str = "ap:PresentationFormat";
    const ATTRS: &'static [AttrSpec] = &[];
    const CONTENT: Content = Content::Text(SimpleType::String);
}
impl ChildOf<pml::Properties> for PresentationFormat {}

/// Writes `p:sldSz@cx/@cy` and removes `@type` (= `custom`), creating the
/// element at its schema position when absent.
fn write_sld_sz(doc: &mut XmlDocument, cx: i64, cy: i64) -> Result<()> {
    let mut pres = doc.lens_mut::<pml::Presentation>()?;
    let mut size = pres.get_or_insert::<pml::SlideSize>()?;
    size.preserve_attribute_spelling();
    set_coordinate(&mut size, "cx", cx)?;
    set_coordinate(&mut size, "cy", cy)?;
    size.remove_attr(pml::SlideSize::ATTR_TYPE)?;
    Ok(())
}

/// Whether `p:sldSz` occurs anywhere inside `mc:AlternateContent`.
fn sld_sz_in_alternate_content(root: &RawNode) -> bool {
    fn walk(node: &RawNode, in_ac: bool) -> bool {
        for child in node.elements() {
            let in_ac = in_ac || child.is(ooxml_core::name::MC_ALTERNATE_CONTENT);
            if in_ac && child.is(p("sldSz")) {
                return true;
            }
            if walk(child, in_ac) {
                return true;
            }
        }
        false
    }
    walk(root, false)
}

/// The masters, layouts and notes master of the template, in document
/// order (relationships that do not resolve are skipped: the template's
/// always do).
fn template_parts(pkg: &mut Package, main: &str) -> Result<(Vec<String>, Vec<String>, Option<String>)> {
    let id_list = |doc: &XmlDocument, list: &'static str, entry: &'static str| -> Vec<String> {
        doc.root()
            .elements()
            .filter(|e| e.is(p(list)))
            .flat_map(|l| l.elements().filter(|e| e.is(p(entry))))
            .filter_map(|e| e.attr(QName::new(R_NS, "id")).map(str::to_owned))
            .collect()
    };
    let rels = pkg.relationships(main)?;
    let masters: Vec<String> = id_list(pkg.xml_part(main)?, "sldMasterIdLst", "sldMasterId")
        .into_iter()
        .filter_map(|rid| rels.by_id(&rid).and_then(|r| rels.resolve(r)))
        .filter(|part| pkg.contains(part))
        .collect();
    let mut layouts = Vec::new();
    for master in &masters {
        let mrels = pkg.relationships(master)?;
        layouts.extend(
            id_list(pkg.xml_part(master)?, "sldLayoutIdLst", "sldLayoutId")
                .into_iter()
                .filter_map(|rid| mrels.by_id(&rid).and_then(|r| mrels.resolve(r)))
                .filter(|part| pkg.contains(part)),
        );
    }
    let notes_master = id_list(pkg.xml_part(main)?, "notesMasterIdLst", "notesMasterId")
        .into_iter()
        .filter_map(|rid| rels.by_id(&rid).and_then(|r| rels.resolve(r)))
        .find(|part| pkg.contains(part));
    Ok((masters, layouts, notes_master))
}

fn extended_properties_part(pkg: &Package) -> Option<String> {
    pkg.package_relationships()
        .by_type(REL_EXTENDED_PROPERTIES)
        .filter_map(|r| pkg.package_relationships().resolve(r))
        .find(|part| pkg.contains(part))
}

/// Builds the template at `size` (ADR-0035 §1): `p:sldSz`, the per-axis
/// scaling of the master and layouts, the notes-master slide-image refit,
/// and `PresentationFormat`. The caller checked that `size` differs from
/// [`DEFAULT_SLIDE_SIZE`].
pub(crate) fn rescale_template(pkg: &mut Package, size: (i64, i64)) -> Result<()> {
    let main = pkg
        .main_document_part()
        .ok_or_else(|| Error::NotAPresentation("no officeDocument relationship".into()))?;
    {
        let doc = pkg.xml_part_mut(&main)?;
        write_sld_sz(doc, size.0, size.1)?;
    }
    let (masters, layouts, notes_master) = template_parts(pkg, &main)?;
    for part in masters.iter().chain(layouts.iter()) {
        let doc = pkg.xml_part_mut(part)?;
        scale_part(doc, part, size)?;
    }
    if let Some(notes_master) = notes_master {
        let doc = pkg.xml_part_mut(&notes_master)?;
        crate::slides::notes::refit_slide_images(doc, size)?;
    }
    if let Some(app) = extended_properties_part(pkg) {
        let doc = pkg.xml_part_mut(&app)?;
        let mut root = doc.lens_mut::<pml::Properties>()?;
        match root.child_mut::<PresentationFormat>() {
            Some(mut format) => format.set_text("Custom")?,
            None => {
                return Err(Error::UnsupportedContent(format!(
                    "template {app} has no PresentationFormat"
                )));
            }
        }
    }
    Ok(())
}

/// The current `p:sldSz` of a presentation root, if present and numeric.
fn current_size(root: &RawNode) -> Option<(i64, i64)> {
    let node = child(root, p("sldSz"))?;
    let dimension = |name| node.attr(un(name))?.parse::<i64>().ok();
    Some((dimension("cx")?, dimension("cy")?))
}

impl crate::Presentation {
    /// Sets the slide size of an existing deck (ADR-0035 §2): only
    /// `p:sldSz@cx/@cy` change, and `@type` is removed when the size
    /// actually changes. An equal size is a no-op. A deck without
    /// `p:sldSz` (it is optional in the schema) gets one at its schema
    /// position.
    ///
    /// Unlike PowerPoint's "Slide Size" dialog, nothing is scaled: every
    /// object keeps its absolute position, so changing the size of a
    /// populated deck misplaces objects. `a:xfrm` anywhere and
    /// `docProps/app.xml` are untouched, and the notes master and any
    /// existing notes slides keep the old slide-image proportions (only a
    /// notes master created afterwards matches the new size).
    ///
    /// Refusals ([`Error::ValueOutOfRange`] outside
    /// 914,400..=51,206,400, [`Error::InsideAlternateContent`] when
    /// `p:sldSz` sits inside `mc:AlternateContent`) change nothing.
    pub fn set_slide_size(&mut self, cx: i64, cy: i64) -> Result<()> {
        check_range(cx, cy)?;
        let main = self.main.clone();
        if current_size(self.pkg.xml_part(&main)?.root()) == Some((cx, cy)) {
            return Ok(());
        }
        if sld_sz_in_alternate_content(self.pkg.xml_part(&main)?.root()) {
            return Err(Error::InsideAlternateContent);
        }
        write_sld_sz(self.pkg.xml_part_mut(&main)?, cx, cy)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_bounds() {
        assert!(check_range(914_400, 51_206_400).is_ok());
        for (cx, cy) in [(914_399, 6_858_000), (51_206_401, 6_858_000), (12_192_000, 0)] {
            assert!(matches!(
                check_range(cx, cy),
                Err(Error::ValueOutOfRange { .. })
            ));
        }
    }

    #[test]
    fn scales_off_ext_and_child_offsets() {
        let mut doc = XmlDocument::parse(
            "<a:graphicFrame xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
             <a:xfrm><a:off x=\"1524000\" y=\"1122363\"/><a:ext cx=\"9144000\" cy=\"2387600\"/>\
             <a:chOff x=\"100\" y=\"200\"/><a:chExt cx=\"300\" cy=\"400\"/></a:xfrm>\
             </a:graphicFrame>"
                .as_bytes(),
        )
        .unwrap();
        // 0.75 per axis: 1122363 · 0.75 = 841772.25 rounds down.
        scale_part(&mut doc, "test", (9_144_000, 5_143_500)).unwrap();
        let out = doc.serialize();
        assert!(out.contains("<a:off x=\"1143000\" y=\"841772\"/>"), "{out}");
        assert!(out.contains("<a:ext cx=\"6858000\" cy=\"1790700\"/>"), "{out}");
        assert!(out.contains("<a:chOff x=\"75\" y=\"150\"/>"), "{out}");
        assert!(out.contains("<a:chExt cx=\"225\" cy=\"300\"/>"), "{out}");
    }
}
