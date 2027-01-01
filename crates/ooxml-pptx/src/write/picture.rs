//! Slide-local picture creation (ADR-0012 §4.5).
//!
//! `add_picture` sniffs the image type from the magic bytes (never from a
//! name), deduplicates the media part by SHA-256 against every existing part
//! with the same image content type, registers the content type per review N7, adds
//! (or reuses) the slide → image relationship, and appends a `p:pic` at the
//! end of `p:spTree` (top of z-order). Like every Phase 2 operation it is one
//! registry transaction: every refusal happens before `Package::apply`, so a
//! refused call leaves the package byte-identical.

use core::fmt::NumBuffer;

use ooxml_core::package::RegistryRefusal;
use ooxml_core::{ElementSpec, LensMut, NsDecl, Package, PartNameRequest, RegistryPlan, Target};
use ooxml_schema::{dml, pml};
use sha2::{Digest, Sha256};

use super::shape_properties::{validate_rect, write_box};
use super::text_box::{direct_child, has_shape};
use super::{EditPart, Guard, ShapeMut, SheetId, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::{A_NS, REL_IMAGE, R_NS};
use crate::read::c_nv_pr_path;
use crate::refs::SlideRefs;
use crate::resolve::Rect;
use crate::slides::next_shape_id_in_part;

#[cfg(test)]
mod svg_tests;

// Private markers for creation only. The generated parent slots already
// include these QNames. Reuse the matching DrawingML attribute models.
use ooxml_core::{AttrSpec, ChildOf, Content, QName, Slot};

enum SourceRectangle {}
impl ElementSpec for SourceRectangle {
    const QNAME: QName = QName::new(A_NS, "srcRect");
    const SDK_NAME: &'static str = "a:CT_RelativeRect/a:srcRect";
    const ATTRS: &'static [AttrSpec] = dml::FillRectangle::ATTRS;
    const CONTENT: Content = dml::FillRectangle::CONTENT;
}
impl ChildOf<pml::BlipFill> for SourceRectangle {}

enum BlipExtensionList {}
impl ElementSpec for BlipExtensionList {
    const QNAME: QName = dml::ExtensionList::QNAME;
    const SDK_NAME: &'static str = "a:CT_BlipExtensionList/a:extLst";
    const ATTRS: &'static [AttrSpec] = &[];
    const CONTENT: Content = dml::ExtensionList::CONTENT;
}
impl ChildOf<dml::Blip> for BlipExtensionList {}

enum BlipExtension {}
impl ElementSpec for BlipExtension {
    const QNAME: QName = dml::Extension::QNAME;
    const SDK_NAME: &'static str = "a:CT_BlipExtension/a:ext";
    const ATTRS: &'static [AttrSpec] = dml::Extension::ATTRS;
    const CONTENT: Content = Content::Slots(&[Slot {
        names: &[dml::SVGBlip::QNAME],
        wildcard: None,
        max_each: Some(1),
        max_total: Some(1),
    }]);
}
impl ChildOf<BlipExtensionList> for BlipExtension {}
impl ChildOf<BlipExtension> for dml::SVGBlip {}

const EMU_PER_INCH: u64 = 914_400;

/// What the magic bytes and the header say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ImageInfo {
    content_type: &'static str,
    ext: &'static str,
    width: u32,
    height: u32,
    /// Dots per inch (x, y), when the file states them.
    dpi: Option<(f64, f64)>,
}

fn be16(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)))
}
fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn le16(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)))
}

/// Sniffs PNG, JPEG or GIF from the magic bytes (never from a name) and
/// reads the pixel size and DPI from the header (same rules as
/// `ooxml-docx`'s `sniff`, ADR-0011 §3: PNG `pHYs` in pixels per metre,
/// JPEG JFIF units, GIF with no DPI; unlike that copy, a zero width or
/// height refuses for every format, PNG included).
pub(crate) fn sniff(b: &[u8]) -> Option<ImageInfo> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        if b.get(12..16)? != b"IHDR" {
            return None;
        }
        let (width, height) = (be32(b, 16)?, be32(b, 20)?);
        if width == 0 || height == 0 {
            return None;
        }
        let mut dpi = None;
        let mut i = 8;
        while i + 8 <= b.len() {
            let len = be32(b, i)? as usize;
            let ty = b.get(i + 4..i + 8)?;
            if ty == b"pHYs" && len >= 9 {
                let (x, y, unit) = (be32(b, i + 8)?, be32(b, i + 12)?, *b.get(i + 16)?);
                if unit == 1 && x > 0 && y > 0 {
                    // pixels per metre, rounded to whole dots per inch (3780 → 96, 5670 → 144)
                    let dx = (f64::from(x) * 0.0254).round();
                    let dy = (f64::from(y) * 0.0254).round();
                    dpi = (dx > 0.0 && dy > 0.0).then_some((dx, dy));
                }
            }
            if ty == b"IDAT" || ty == b"IEND" {
                break;
            }
            i = i.checked_add(12 + len)?;
        }
        return Some(ImageInfo { content_type: "image/png", ext: "png", width, height, dpi });
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        let mut dpi = None;
        while i + 4 <= b.len() {
            if b[i] != 0xFF {
                return None;
            }
            let marker = b[i + 1];
            if marker == 0xFF {
                i += 1;
                continue;
            }
            let len = be16(b, i + 2)? as usize;
            if marker == 0xE0 && b.get(i + 4..i + 9) == Some(b"JFIF\0") {
                let (unit, x, y) = (*b.get(i + 11)?, be16(b, i + 12)?, be16(b, i + 14)?);
                if x > 0 && y > 0 {
                    dpi = match unit {
                        1 => Some((f64::from(x), f64::from(y))),
                        2 => Some((f64::from(x) * 2.54, f64::from(y) * 2.54)),
                        _ => None,
                    };
                }
            }
            if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                let (height, width) = (be16(b, i + 5)?, be16(b, i + 7)?);
                return (width > 0 && height > 0).then_some(ImageInfo { content_type: "image/jpeg", ext: "jpeg", width, height, dpi });
            }
            i = i.checked_add(2 + len)?;
        }
        return None;
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        let (width, height) = (le16(b, 6)?, le16(b, 8)?);
        return (width > 0 && height > 0).then_some(ImageInfo { content_type: "image/gif", ext: "gif", width, height, dpi: None });
    }
    None
}

impl ImageInfo {
    /// The pixel size in EMU at the image's DPI (96 when the file states
    /// none, the python-pptx rule).
    fn emu(self) -> (u64, u64) {
        let (dx, dy) = self.dpi.unwrap_or((96.0, 96.0));
        let f = |px: u32, dpi: f64| ((f64::from(px) * EMU_PER_INCH as f64 / dpi).round() as u64).max(1);
        (f(self.width, dx), f(self.height, dy))
    }
}

/// An existing part with the same image content type holding these bytes
/// (ADR-0012 §4.5: SHA-256, then byte equality).
fn find_media(package: &Package, content_type: &str, bytes: &[u8]) -> Result<Option<String>> {
    let digest = Sha256::digest(bytes);
    for name in package.part_names() {
        if !package.content_type(name).is_some_and(|t| t.eq_ignore_ascii_case(content_type)) {
            continue;
        }
        let candidate = package.read_part(name)?;
        if candidate.len() != bytes.len() || Sha256::digest(&candidate) != digest {
            continue;
        }
        if candidate == bytes {
            return Ok(Some(name.to_owned()));
        }
    }
    Ok(None)
}

/// This slide's `image` relationship to `target`, if one already exists.
fn existing_image_rel(package: &Package, slide: &str, target: &str) -> Result<Option<String>> {
    let rels = package.relationships(slide)?;
    for r in rels.by_type(REL_IMAGE) {
        if rels.resolve(r).as_deref().and_then(|t| package.part_name(t)) == Some(target) {
            return Ok(Some(r.id.clone()));
        }
    }
    Ok(None)
}

/// The media part for `bytes` and `slide`'s `image` relationship to it:
/// an existing part with identical bytes is reused (SHA-256, then byte
/// equality), else a new `ppt/media/image{N}.{ext}` is planned with its
/// content type (review N7); an existing relationship of `slide` to that
/// part is reused, else one is planned. Shared by `add_picture` and slide
/// picture backgrounds (`SlideMut::set_background`, G6).
pub(crate) fn ensure_image_media(
    plan: &mut RegistryPlan,
    package: &Package,
    slide: &str,
    info: &ImageInfo,
    bytes: &[u8],
) -> Result<(String, String)> {
    let target = match find_media(package, info.content_type, bytes)? {
        Some(existing) => existing,
        None => {
            // N7: an existing `Default` for the extension with the same
            // type needs nothing (the core plans nothing and returns
            // `Ok(false)`); with another type, or when a part with that
            // extension and no `Override` exists, the new part takes an
            // `Override` instead of an error.
            match plan.add_default_content_type(package, info.ext, info.content_type) {
                Ok(_) => {}
                Err(ooxml_core::Error::RegistryRefused {
                    reason: RegistryRefusal::DefaultExists { .. } | RegistryRefusal::WouldRetypePart { .. },
                    ..
                }) => {}
                Err(error) => return Err(error.into()),
            }
            plan.add_part(
                package,
                PartNameRequest::Numbered(format!("ppt/media/image{{}}.{ext}", ext = info.ext)),
                info.content_type,
                bytes.to_vec(),
            )?
        }
    };
    let rid = match existing_image_rel(package, slide, &target)? {
        Some(rid) => rid,
        None => plan.add_relationship(package, Some(slide), REL_IMAGE, Target::Part(target.clone()))?,
    };
    Ok((target, rid))
}

/// Fractions trimmed from each edge in thousandths of a percent.
/// Negative edges extend the image bounds. Opposite edges must total less than 100_000.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PictureCrop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Outline used to clip a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureGeometry {
    #[default]
    Rect,
    RoundRect,
    Ellipse,
}

/// Optional settings for a newly added picture.
#[derive(Clone, Copy, Debug, Default)]
pub struct PictureOptions<'a> {
    pub crop: Option<PictureCrop>,
    pub geometry: PictureGeometry,
    /// When present, the raster argument must be the PNG fallback.
    pub svg: Option<&'a [u8]>,
    /// Opacity as `a:blip/a:alphaModFix@amt`, in thousandths of a percent
    /// (0–100000; 100000 is opaque). Out of range is [`Error::ValueOutOfRange`].
    pub alpha: Option<i32>,
}

fn safe_css(css: &str) -> bool {
    // Refuse CSS escapes rather than guessing how a viewer decodes identifiers.
    // With no backslash, a quote inside a string cannot be escaped, so the
    // scan below tracks strings with a plain quote flag.
    if css.contains('\\') {
        return false;
    }
    // Strip /* */ comments only outside '...' and "..." strings: the
    // delimiters inside a string are string contents, and cutting the text
    // between two such strings would hide an active url(...) (review P1:
    // font-family:'/*';fill:url(...);font-family:'*/'). Unterminated
    // comments and strings are refused rather than guessed at.
    let mut compact = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut quote: Option<char> = None;
    let mut in_comment = false;
    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
            }
            continue;
        }
        if let Some(q) = quote {
            // CSS ends a string at an unescaped newline (LF, CR, FF) as
            // bad-string, so the text after it stays active; keeping the
            // quote open would hide an active url(...) inside a fake
            // comment (review P1).
            if c == '\n' || c == '\r' || c == '\u{C}' {
                return false;
            }
            compact.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            compact.push(c);
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
        } else {
            compact.push(c);
        }
    }
    if in_comment || quote.is_some() {
        return false;
    }
    compact.retain(|c| !c.is_ascii_whitespace());
    compact.make_ascii_lowercase();
    !compact.contains("url(") && !compact.contains("@import")
}

fn validate_svg(bytes: &[u8]) -> Result<()> {
    let text = str::from_utf8(bytes).map_err(|_| Error::UnsupportedImage)?;
    // roxmltree disables DTDs by default and resolves XML character references.
    let xml = roxmltree::Document::parse(text).map_err(|_| Error::UnsupportedImage)?;
    let root = xml.root_element();
    if root.tag_name().name() != "svg"
        || !matches!(root.tag_name().namespace(), None | Some("http://www.w3.org/2000/svg"))
    {
        return Err(Error::UnsupportedImage);
    }
    for node in xml.descendants() {
        if node.pi().is_some_and(|pi| pi.target.eq_ignore_ascii_case("xml-stylesheet")) {
            return Err(Error::UnsupportedImage);
        }
        if !node.is_element() {
            continue;
        }
        if matches!(node.tag_name().name(), "foreignObject" | "script") {
            return Err(Error::UnsupportedImage);
        }
        for attr in node.attributes() {
            let value = attr.value();
            let valid = match attr.name() {
                // Judge the data: scheme on the original value: trim() would
                // strip a leading NBSP that URL parsers keep, accepting a
                // relative reference as a fake data: URL (review P1).
                "href" | "src" => value.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:")),
                "style" | "fill" | "stroke" | "filter" | "clip-path" | "mask" | "cursor"
                | "marker" | "marker-start" | "marker-mid" | "marker-end" => safe_css(value),
                _ => true,
            };
            if !valid {
                return Err(Error::UnsupportedImage);
            }
        }
        if node.tag_name().name() == "style" {
            // Reject nested markup before scanning CSS to avoid repeated subtree scans.
            if node.children().any(|child| child.is_element()) {
                return Err(Error::UnsupportedImage);
            }
            let css: String = node.children().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
            if !safe_css(&css) {
                return Err(Error::UnsupportedImage);
            }
        }
    }
    Ok(())
}

impl SlideMut<'_> {
    /// Adds a picture at the front of this slide's z-order (ADR-0012 §4.5).
    ///
    /// The image type (PNG, JPEG, GIF) is sniffed from `bytes`; anything
    /// else is [`Error::UnsupportedImage`]. A `rect` with `cx == 0` and
    /// `cy == 0` takes the image's pixel size at its DPI (96 when the file
    /// states none); any other `rect` follows
    /// [`ShapeMut::set_rect`]'s bounds ([`Error::ValueOutOfRange`]).
    /// Identical bytes reuse one `ppt/media/image{N}.{ext}` part across
    /// slides; an existing `image` relationship of this slide to it is
    /// reused too.
    ///
    /// Errors (nothing changed): [`Error::UnsupportedImage`],
    /// [`Error::ValueOutOfRange`], [`Error::ShapeIdsExhausted`]. An
    /// unreadable comment part, a missing or ambiguous shape tree, or an
    /// indeterminate z-order also refuses before the slide changes.
    pub fn add_picture(&mut self, rect: Rect, bytes: &[u8]) -> Result<ShapeMut<'_>> {
        self.add_picture_with_options(rect, bytes, PictureOptions::default())
    }

    /// Adds a UTF-8 SVG with a PNG fallback. Automatic sizing uses the PNG.
    /// DTDs, `foreignObject`, `script`, non-data `href` or `src` attributes,
    /// element children of `<style>` and CSS URLs/imports
    /// return [`Error::UnsupportedImage`].
    pub fn add_svg_picture(&mut self, rect: Rect, svg: &[u8], png: &[u8]) -> Result<ShapeMut<'_>> {
        self.add_picture_with_options(rect, png, PictureOptions { svg: Some(svg), ..Default::default() })
    }

    /// Adds a picture with optional clipping, cropping and SVG source.
    pub fn add_picture_with_options(&mut self, rect: Rect, bytes: &[u8], options: PictureOptions<'_>) -> Result<ShapeMut<'_>> {
        insert_picture(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Slide(self.info.slide_id),
            rect,
            (bytes, options),
        )
    }
}

/// Adds a picture at the front of a slide's or layout's z-order.
/// Shared by [`SlideMut::add_picture`] and [`LayoutMut::add_picture`].
pub(crate) fn insert_picture<'s>(
    doc: &'s mut EditPart<'_>,
    refs: &SlideRefs,
    styles: &'s [String],
    tables: &'s mut super::table::TableSession,
    sheet: SheetId,
    rect: Rect,
    (bytes, options): (&[u8], PictureOptions<'_>),
) -> Result<ShapeMut<'s>> {
    let info = sniff(bytes).ok_or(Error::UnsupportedImage)?;
    if let Some(svg) = options.svg {
        if info.ext != "png" {
            return Err(Error::UnsupportedImage);
        }
        validate_svg(svg)?;
    }
    if let Some(crop) = options.crop
        && (crop.left.saturating_add(crop.right) >= 100_000
            || crop.top.saturating_add(crop.bottom) >= 100_000)
    {
        return Err(Error::ValueOutOfRange { what: "picture crop" });
    }
    if options.alpha.is_some_and(|amt| !(0..=100_000).contains(&amt)) {
        return Err(Error::ValueOutOfRange { what: "picture alpha" });
    }
    let rect = if rect.cx == 0 && rect.cy == 0 {
        let (cx, cy) = info.emu();
        Rect {
            x: rect.x,
            y: rect.y,
            cx: i64::try_from(cx).map_err(|_| Error::ValueOutOfRange { what: "image size" })?,
            cy: i64::try_from(cy).map_err(|_| Error::ValueOutOfRange { what: "image size" })?,
        }
    } else {
        rect
    };
    validate_rect(rect)?;

    let mut staged = doc.clone();
    let EditPart::Package { package, name, .. } = &mut *doc else {
        unreachable!("picture creation always edits a package part");
    };
    let id = next_shape_id_in_part(package, name)?;

    let mut plan = RegistryPlan::new(package);
    let (_, rid) = ensure_image_media(&mut plan, package, name, &info, bytes)?;

    let svg_rid = if let Some(svg) = options.svg {
        let vector = ImageInfo { content_type: "image/svg+xml", ext: "svg", ..info };
        Some(ensure_image_media(&mut plan, package, name, &vector, svg)?.1)
    } else {
        None
    };

    let root = staged.root();
    let csld = direct_child::<pml::CommonSlideData>(root)?;
    let tree =
        direct_child::<pml::ShapeTree>(node_at(root, &[csld]).expect("direct child exists"))?;
    let shape_path = {
        let mut tree = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
        let mut pic = tree.insert_with_ns::<pml::Picture>(&[NsDecl::new("a", A_NS), NsDecl::new("r", R_NS)])?;
        fill_picture(&mut pic, id, rect, &rid, svg_rid.as_deref(), options)?;
        pic.path().to_vec()
    };
    // As in `add_text_box`: the ranked append may place the new picture
    // before an AC whose interval covers both the shape and extension
    // slots. A shape in any such branch would still draw above it.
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

fn fill_picture(pic: &mut LensMut<'_, pml::Picture>, id: u32, rect: Rect, rid: &str, svg_rid: Option<&str>, options: PictureOptions<'_>) -> Result<()> {
    let mut nonvisual = pic.insert::<pml::NonVisualPictureProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_NAME,
        &format!("Picture {}", id - 1),
    )?;
    nonvisual
        .insert::<pml::NonVisualPictureDrawingProperties>()?
        .insert::<dml::PictureLocks>()?
        .set_attr(dml::PictureLocks::ATTR_NO_CHANGE_ASPECT, "1")?;
    nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;

    let mut fill = pic.insert::<pml::BlipFill>()?;
    let mut blip = fill.insert::<dml::Blip>()?;
    blip.set_attr(dml::Blip::ATTR_R_EMBED, rid)?;
    if let Some(amt) = options.alpha {
        dml::AlphaModulationFixedViewMut(blip.insert::<dml::AlphaModulationFixed>()?).set_amount(amt)?;
    }
    if let Some(svg_rid) = svg_rid {
        let mut list = blip.insert::<BlipExtensionList>()?;
        let mut ext = list.insert::<BlipExtension>()?;
        ext.set_attr(dml::Extension::ATTR_URI, "{96DAC541-7B7A-43D3-8B79-37D633B846F1}")?;
        ext.insert_with_ns::<dml::SVGBlip>(&[NsDecl::new("asvg", dml::NS_ASVG)])?
            .set_attr(dml::SVGBlip::ATTR_R_EMBED, svg_rid)?;
    }
    if let Some(crop) = options.crop {
        use dml::FillRectangle as Src;
        let mut src = fill.insert::<SourceRectangle>()?;
        for (attr, value) in [
            (Src::ATTR_L, crop.left),
            (Src::ATTR_T, crop.top),
            (Src::ATTR_R, crop.right),
            (Src::ATTR_B, crop.bottom),
        ] {
            src.set_attr(attr, value.format_into(&mut NumBuffer::new()))?;
        }
    }
    fill.insert::<dml::Stretch>()?.insert::<dml::FillRectangle>()?;

    let mut properties = pic.insert::<pml::ShapeProperties>()?;
    write_box::<_, dml::Offset, dml::Extents>(&mut properties.insert::<dml::Transform2D>()?, rect)?;
    let mut geometry = properties.insert::<dml::PresetGeometry>()?;
    geometry.set_attr(dml::PresetGeometry::ATTR_PRST, match options.geometry {
        PictureGeometry::Rect => "rect",
        PictureGeometry::RoundRect => "roundRect",
        PictureGeometry::Ellipse => "ellipse",
    })?;
    geometry.insert::<dml::AdjustValueList>()?;
    Ok(())
}

impl ShapeMut<'_> {
    /// Sets the shape's alt text (`cNvPr@descr`), on any kind of shape.
    /// `None` removes it. A character XML 1.0 does not allow is
    /// [`Error::InvalidXmlChar`]; nothing changes then.
    pub fn set_alt_text(&mut self, text: Option<&str>) -> Result<()> {
        if let Some(text) = text
            && let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(text)
        {
            return Err(Error::InvalidXmlChar { ch, offset });
        }
        let mut path = self.path.clone();
        path.extend(c_nv_pr_path(self.node()).ok_or(Error::InvalidShapeId)?);
        let node = node_at(self.doc.root(), &path).ok_or(Error::InvalidShapeId)?;
        if !node.is(pml::NonVisualDrawingProperties::QNAME) {
            return Err(Error::UnsupportedContent("non-PresentationML cNvPr".into()));
        }
        if node.attr(pml::NonVisualDrawingProperties::ATTR_DESCR) == text {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        {
            let mut props = staged.lens_mut_at::<pml::NonVisualDrawingProperties>(&path)?;
            match text {
                Some(text) => props.set_attr(pml::NonVisualDrawingProperties::ATTR_DESCR, text)?,
                None => {
                    props.remove_attr(pml::NonVisualDrawingProperties::ATTR_DESCR)?;
                }
            }
        }
        if staged.is_dirty() {
            *self.doc = staged;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffing() {
        // 2×3 PNG with pHYs 3780 px/m (96 dpi)
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\x08\x06\0\0\0\0\0\0\0".to_vec();
        png.extend(b"\0\0\0\x09pHYs\0\0\x0e\xc4\0\0\x0e\xc4\x01\0\0\0\0");
        let i = sniff(&png).unwrap();
        assert_eq!((i.content_type, i.ext, i.width, i.height), ("image/png", "png", 2, 3));
        assert!((i.dpi.unwrap().0 - 96.0).abs() < 0.1);
        assert_eq!(i.emu(), (2 * 914_400 / 96, 3 * 914_400 / 96));
        let gif = b"GIF89a\x05\0\x07\0\0\0\0";
        let i = sniff(gif).unwrap();
        assert_eq!((i.content_type, i.ext, i.width, i.height, i.dpi), ("image/gif", "gif", 5, 7, None));
        // JPEG: SOI, APP0 JFIF 72 dpi, SOF0 8x4
        let jpg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 1, 0, 72, 0, 72, 0, 0, 0xFF, 0xC0, 0, 11, 8, 0,
            4, 0, 8, 1, 1, 0x11, 0,
        ];
        let i = sniff(&jpg).unwrap();
        assert_eq!((i.content_type, i.ext, i.width, i.height, i.dpi), ("image/jpeg", "jpeg", 8, 4, Some((72.0, 72.0))));
        assert_eq!(i.emu(), (8 * 914_400 / 72, 4 * 914_400 / 72));
        assert!(sniff(b"<svg/>").is_none());
        assert!(sniff(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(sniff(b"GIF89a\x00\0\x00\0").is_none());
        // a zero width or height refuses for every format (review m2)
        let zero_w = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\0\0\0\0\x03\x08\x06\0\0\0\0\0\0\0";
        assert!(sniff(zero_w).is_none());
        let zero_h = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\0\x08\x06\0\0\0\0\0\0\0";
        assert!(sniff(zero_h).is_none());
    }

    #[test]
    fn css_newline_inside_string_is_refused() {
        // A newline inside a CSS string ends it as bad-string, so the
        // fill:url(...) after the fake comment stays active (review P1).
        // FF (U+000C) cannot travel through XML 1.0 even as a char ref,
        // so it is covered here rather than end to end.
        for nl in ['\n', '\r', '\u{C}'] {
            let css = format!(
                "x:'{nl}'/*';fill:url(https://example.org/a.svg#p);font-family:'*/'{nl}'"
            );
            assert!(!safe_css(&css), "{nl:?}");
        }
        // Newlines outside strings are plain whitespace and stay accepted.
        assert!(safe_css("a{fill:red}\n.b{fill:blue}"));
        assert!(safe_css("font-family:'/*'"));
    }
}
