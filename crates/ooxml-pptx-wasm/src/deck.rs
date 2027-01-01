use crate::plan::*;
use ooxml_core::{ElementSpec, EnumType, RawNode};
use ooxml_pptx::{
    AutofitSpec, Edge, FontRef, FormatChange::Set, Insets, LayoutMut, LayoutRef, Line as TableLine, LineEnd,
    LineSpec, LinkEvent, LinkSpec, LinkTarget, NewOptions, PictureCrop, PictureGeometry, PictureOptions,
    PlaceholderKind, Presentation, Rect, RunFill, RunFormat, ShadowKind, ShadowSpec, ShapeFill, ShapeMut,
    ShapeRef, Side, SlideBackground, SlideMut, TabStop, TextBodyMut, TextStyleKind, ThemeColor, ThemeColorSlot,
    UnderlineFill,
};
use ooxml_core::value::DmlPercent;
use std::collections::HashMap;
use ooxml_schema::pml::PlaceholderShape;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckInfo {
    pub sha256: String,
    pub slide_size: Dimensions,
    pub slide_count: usize,
    pub masters: Vec<Master>,
    pub sections: Vec<Section>,
}

#[derive(Serialize)]
pub struct Dimensions {
    pub cx: i64,
    pub cy: i64,
}

#[derive(Serialize)]
pub struct Master {
    pub part: String,
    pub layouts: Vec<LayoutInfo>,
    #[serde(rename = "placeholderIndices")]
    pub placeholder_indices: Vec<u32>,
}

#[derive(Serialize)]
pub struct LayoutInfo {
    pub part: String,
    pub name: String,
    /// `p:sldLayout@type`; absent when the layout has none.
    pub r#type: Option<String>,
    pub placeholders: Vec<PlaceholderInfo>,
    #[serde(skip)]
    layout: LayoutRef,
}

#[derive(Serialize)]
pub struct PlaceholderInfo {
    pub name: String,
    pub r#type: String,
    pub idx: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub name: String,
    pub slide_count: usize,
}

trait At<T> {
    fn at(self, path: &str) -> Result<T>;
}

impl<T> At<T> for ooxml_pptx::Result<T> {
    fn at(self, path: &str) -> Result<T> {
        self.map_err(|e| error(e.kind(), path, e.to_string()))
    }
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn placeholder(shape: &ShapeRef<'_>) -> ooxml_pptx::Result<Option<PlaceholderInfo>> {
    let Some(ph) = shape.placeholder() else { return Ok(None) };
    let idx = ph.view().0.attr(PlaceholderShape::ATTR_IDX).map(|_| ph.idx()).transpose()?;
    Ok(Some(PlaceholderInfo {
        name: shape.name().unwrap_or_default().into(),
        r#type: ph.kind().as_str().into(),
        idx,
    }))
}

fn part(name: &str) -> String {
    format!("/{}", name.trim_start_matches('/'))
}

// Match ADR-0036 even for placeholders outside the direct shape list.
fn master_indices(root: &RawNode) -> Vec<u32> {
    let mut indices = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if node.is(PlaceholderShape::QNAME)
            && let Some(idx) = node.attr(PlaceholderShape::ATTR_IDX).and_then(|v| v.parse().ok())
        {
            indices.push(idx);
        }
        pending.extend(node.elements());
    }
    indices
}

fn facts(pres: &mut Presentation, sha256: String) -> Result<DeckInfo> {
    let layouts = pres.layouts().at("/base")?;
    let deck = pres.deck().at("/base")?;
    let (cx, cy) = deck.slide_size().ok_or_else(|| error("UnsupportedContent", "/base", "missing slide size"))?;
    let mut masters: Vec<_> = deck.masters().iter().map(|m| Master {
        part: part(m.part().part_name()), layouts: vec![],
        placeholder_indices: master_indices(m.part().root()),
    }).collect();
    let sheets = deck.layouts();
    for layout in layouts {
        let master = masters.get_mut(layout.master_index)
            .filter(|m| m.part == part(&layout.master_part))
            .ok_or_else(|| error("UnsupportedContent", "/base", "missing master"))?;
        let sheet = sheets.iter().find(|s| s.part().part_name() == layout.part)
            .ok_or_else(|| error("UnsupportedContent", "/base", "missing layout"))?;
        let placeholders = sheet.shapes().iter().filter_map(|s| placeholder(s).transpose())
            .collect::<ooxml_pptx::Result<_>>().at("/base")?;
        master.layouts.push(LayoutInfo {
            part: part(&layout.part), name: layout.name.clone().unwrap_or_default(),
            r#type: layout.layout_type.clone(), placeholders, layout,
        });
    }
    let sections = deck.sections().into_iter().flat_map(|s| s.sections).map(|s| Section {
        name: s.name.into(), slide_count: s.slide_ids.len(),
    }).collect();
    Ok(DeckInfo { sha256, slide_size: Dimensions { cx, cy }, slide_count: deck.slide_count(), masters, sections })
}

/// Read the deck facts against which a version 1 plan is resolved.
pub fn inspect(bytes: &[u8]) -> Result<DeckInfo> {
    facts(&mut Presentation::from_bytes(bytes.to_vec()).at("/base")?, digest(bytes))
}

/// True when an `href`/`src` attribute starts with `data:` (ADR-0037 §2). An unparsable
/// document is left to ooxml-pptx, which refuses it.
fn has_data_reference(svg: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(svg) else { return false };
    let Ok(xml) = roxmltree::Document::parse(text) else { return false };
    xml.descendants().filter(|n| n.is_element()).flat_map(|n| n.attributes()).any(|a| {
        matches!(a.name(), "href" | "src") && a.value().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:"))
    })
}

enum Canvas<'a, 'b> {
    Slide(&'a mut SlideMut<'b>),
    Layout(&'a mut LayoutMut<'b>),
}

impl Placeholder {
    fn matches(&self, ph: &PlaceholderInfo) -> bool {
        self.r#type.is_none_or(|t| t.0.as_str() == ph.r#type)
            && self.idx.is_none_or(|idx| Some(idx) == ph.idx)
    }
}

impl Link {
    fn check(&self, total: usize, path: &str) -> Result<()> {
        if self.url.is_some() == self.slide.is_some() {
            return Err(invalid(path, "expected exactly one of url and slide"));
        }
        if let Some(n) = self.slide
            && !(1..=total as i64).contains(&n) {
            return Err(error("LinkSlideNotFound", &format!("{path}/slide"), format!("slide {n} outside 1..={total}")));
        }
        Ok(())
    }

    fn spec(&self, targets: &HashMap<i64, LinkTarget>, path: &str, text_color: bool) -> Result<LinkSpec> {
        let target = match (&self.url, self.slide) {
            (Some(url), None) => LinkTarget::Url(url.clone()),
            (None, Some(n)) => targets.get(&n).cloned()
                .ok_or_else(|| error("LinkSlideNotFound", &format!("{path}/slide"), "slide target missing"))?,
            _ => return Err(invalid(path, "expected exactly one of url and slide")),
        };
        Ok(LinkSpec { target, tooltip: self.tooltip.clone(), highlight_click: false, text_color })
    }
}

impl Shape {
    fn validate_shadow(&self, path: &str) -> Result<()> {
        if let Some(shadow) = &self.shadow {
            let (kind, body) = match shadow {
                Shadow::Outer(body) => ("outer", body),
                Shadow::Inner(body) => ("inner", body),
            };
            body.color.spec(&format!("{path}/shadow/{kind}/color"))?;
        }
        Ok(())
    }

    fn validate_picture(&self, media: &[MediaKind], total: usize, path: &str) -> Result<()> {
        let absent = [
            ("placeholder", self.placeholder.is_some()), ("geometry", self.geometry.is_some()),
            ("textBox", self.text_box.is_some()), ("fill", self.fill.is_some()), ("line", self.line.is_some()),
            ("paragraphs", !self.paragraphs.is_empty()),
            ("body", self.body.anchor.is_some() || self.body.insets.is_some() || self.body.wrap.is_some() || self.body.autofit.is_some()),
        ];
        for (field, present) in absent {
            if present {
                return Err(invalid(&format!("{path}/{field}"), "not allowed on a picture"));
            }
        }
        if self.rect.is_none() {
            return Err(invalid(&format!("{path}/rect"), "required on a picture"));
        }
        match self.media {
            None => return Err(invalid(&format!("{path}/media"), "required on a picture")),
            Some(m) if self.svg.is_none() && media.get(m) == Some(&MediaKind::Svg) =>
                return Err(error("UnsupportedImage", &format!("{path}/media"), "svg requires a PNG fallback and picture.svg")),
            Some(m) if m >= media.len() => return Err(invalid(&format!("{path}/media"), "media index out of range")),
            _ => {}
        }
        if let Some(svg) = self.svg {
            // The SVG is a second media item; `media` is its PNG fallback (ooxml-pptx add_picture_with_options).
            if svg >= media.len() || media[svg] != MediaKind::Svg {
                return Err(invalid(&format!("{path}/svg"), "expected the index of an svg media item"));
            }
            if media[self.media.expect("checked above")] != MediaKind::Png {
                return Err(invalid(&format!("{path}/media"), "the fallback of an svg picture must be png"));
            }
        }
        if let Some(c) = &self.crop
            && (c.l.0 + c.r.0 >= 100_000 || c.t.0 + c.b.0 >= 100_000)
        {
            return Err(error("ValueOutOfRange", &format!("{path}/crop"), "opposite crop edges must total less than 100000"));
        }
        if let Some(link) = &self.link {
            link.check(total, &format!("{path}/link"))?;
        }
        self.validate_shadow(path)
    }

    fn validate(&self, placeholders: &[PlaceholderInfo], used: &mut [bool], media: &[MediaKind], total: usize, path: &str) -> Result<()> {
        if self.kind == "picture" {
            return self.validate_picture(media, total, path);
        }
        if self.kind != "shape" {
            return Err(invalid(&format!("{path}/kind"), "expected shape or picture"));
        }
        for (field, present) in [
            ("media", self.media.is_some()), ("altText", self.alt_text.is_some()), ("svg", self.svg.is_some()),
            ("crop", self.crop.is_some()), ("rounding", self.rounding.is_some()), ("alpha", self.alpha.is_some()),
        ] {
            if present {
                return Err(invalid(&format!("{path}/{field}"), "only allowed on a picture"));
            }
        }
        let fields = [
            ("rect", self.rect.is_some()), ("geometry", self.geometry.is_some()),
            ("textBox", self.text_box.is_some()), ("fill", self.fill.is_some()), ("line", self.line.is_some()),
            ("rot", self.rot.is_some()), ("flipH", self.flip_h.is_some()), ("flipV", self.flip_v.is_some()),
            ("shadow", self.shadow.is_some()),
        ];
        if let Some(ph) = &self.placeholder {
            // rect, geometry, fill and line may restate the placeholder as an ordinary
            // shape (PptxGenJS writes defineSlideMaster placeholder text that way,
            // src/gen-objects.ts:1021-1026, src/gen-xml.ts:390-500); the rest stays the layout's.
            for (field, present) in fields {
                if present && !matches!(field, "rect" | "geometry" | "fill" | "line") {
                    return Err(error("UnsupportedInUnit", &format!("{path}/{field}"), "cannot override placeholder geometry or style"));
                }
            }
            if self.geometry.as_ref().is_some_and(|g| g.adj.is_some()) {
                return Err(error("UnsupportedInUnit", &format!("{path}/geometry/adj"), "cannot adjust a placeholder's geometry"));
            }
            let p = format!("{path}/placeholder");
            if ph.r#type.is_none() && ph.idx.is_none() {
                return Err(invalid(&p, "expected type or idx"));
            }
            let mut matches = placeholders.iter().enumerate().filter(|(_, info)| ph.matches(info));
            let Some((index, info)) = matches.next() else {
                return Err(error("PlaceholderNotFound", &p, "no matching layout placeholder"));
            };
            if matches.next().is_some() {
                return Err(error("PlaceholderAmbiguous", &p, "multiple matching placeholders"));
            }
            if used[index] {
                return Err(error("PlaceholderReused", &p, "another object already targets this placeholder"));
            }
            used[index] = true;
            if matches!(info.r#type.as_str(), "dt" | "ftr" | "sldNum") {
                return Err(error("UnsupportedInUnit", &p, "placeholder is not cloned by add_slide"));
            }
        } else {
            for (field, present) in &fields[..3] {
                if !present {
                    return Err(invalid(&format!("{path}/{field}"), "required on a new shape"));
                }
            }
        }
        match &self.fill {
            Some(Fill::None(false)) => return Err(invalid(&format!("{path}/fill/none"), "expected true")),
            Some(Fill::Solid(c)) => { c.spec(&format!("{path}/fill/solid"))?; }
            _ => {}
        }
        if let Some(line) = &self.line {
            line.check(&format!("{path}/line"))?;
        }
        if let Some(link) = &self.link {
            link.check(total, &format!("{path}/link"))?;
        }
        if let Some(adj) = self.geometry.as_ref().and_then(|g| g.adj.as_ref()) {
            for (i, (name, _)) in adj.iter().enumerate() {
                if adj[..i].iter().any(|(n, _)| n == name) {
                    return Err(invalid(&format!("{path}/geometry/adj/{i}"), "duplicate adjustment name"));
                }
            }
        }
        self.validate_shadow(path)?;
        validate_paragraphs(&self.paragraphs, total, path)
    }

    fn apply_frame(&self, shape: &mut ShapeMut<'_>, path: &str) -> Result<()> {
        if let Some(name) = &self.name {
            shape.set_name(name).at(&format!("{path}/name"))?;
        }
        if let Some(rot) = self.rot {
            shape.set_rotation(rot.0 as i32).at(&format!("{path}/rot"))?;
        }
        if let Some(flip) = self.flip_h {
            shape.set_flip_h(flip).at(&format!("{path}/flipH"))?;
        }
        if let Some(flip) = self.flip_v {
            shape.set_flip_v(flip).at(&format!("{path}/flipV"))?;
        }
        Ok(())
    }

    fn resolve_targets(link: Option<&Link>, paragraphs: &[Paragraph], pres: &mut Presentation, targets: &mut HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
        let mut one = |link: Option<&Link>, p: &str| -> Result<()> {
            if let Some(n) = link.and_then(|l| l.slide)
                && !targets.contains_key(&n) {
                let id = pres.slide((n - 1) as usize).at(&format!("{p}/slide"))?.info().slide_id;
                targets.insert(n, pres.slide_link_target(id));
            }
            Ok(())
        };
        one(link, &format!("{path}/link"))?;
        for (i, para) in paragraphs.iter().enumerate() {
            for (j, run) in para.runs.iter().enumerate() {
                one(run.link.as_ref(), &format!("{path}/paragraphs/{i}/runs/{j}/link"))?;
            }
        }
        Ok(())
    }

    fn apply_shadow(&self, shape: &mut ShapeMut<'_>, path: &str) -> Result<()> {
        if let Some(shadow) = &self.shadow {
            let (kind, body) = match shadow {
                Shadow::Outer(body) => (ShadowKind::Outer, body),
                Shadow::Inner(body) => (ShadowKind::Inner, body),
            };
            let name = match kind {
                ShadowKind::Outer => "outer",
                ShadowKind::Inner => "inner",
            };
            shape.set_shadow(Some(&ShadowSpec {
                kind, blur: body.blur.0, distance: body.distance.0,
                direction: body.direction.0 as i32,
                color: body.color.spec(&format!("{path}/shadow/{name}/color"))?,
                alpha: Some(body.alpha.0 as i32),
            })).at(&format!("{path}/shadow/{name}"))?;
        }
        Ok(())
    }

    fn apply_picture(&self, slide: &mut Canvas<'_, '_>, media: &[&[u8]], targets: &HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
        let r = self.rect.as_ref().expect("validated rectangle");
        let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
        let bytes = media[self.media.expect("validated media")];
        let options = PictureOptions {
            crop: self.crop.as_ref().map(|c| PictureCrop { left: c.l.0 as i32, top: c.t.0 as i32, right: c.r.0 as i32, bottom: c.b.0 as i32 }),
            geometry: if self.rounding == Some(true) { PictureGeometry::Ellipse } else { PictureGeometry::Rect },
            svg: self.svg.map(|i| media[i]),
            alpha: self.alpha.map(|a| a.0 as i32),
        };
        // ooxml-pptx refuses a DTD, external reference or script in the SVG before anything is written.
        let at = if self.svg.is_some() { "svg" } else { "media" };
        // ADR-0037 §2 also refuses `data:` references, which ooxml-pptx accepts.
        if let Some(svg) = self.svg.map(|i| media[i]) && has_data_reference(svg) {
            return Err(error("UnsupportedImage", &format!("{path}/svg"), "an svg may not embed data: references"));
        }
        let mut pic = match slide { Canvas::Slide(s) => s.add_picture_with_options(rect, bytes, options), Canvas::Layout(l) => l.add_picture_with_options(rect, bytes, options) }
            .at(&format!("{path}/{at}"))?;
        self.apply_frame(&mut pic, path)?;
        // PptxGenJS v4.0.1 src/gen-xml.ts:559 writes `altText || image` into descr; the
        // JS side supplies that fallback, so Rust writes the plan value as given.
        if let Some(text) = &self.alt_text {
            pic.set_alt_text(Some(text)).at(&format!("{path}/altText"))?;
        }
        if let Some(link) = &self.link {
            let p = format!("{path}/link");
            pic.set_action(LinkEvent::Click, Some(&link.spec(targets, &p, false)?)).at(&p)?;
        }
        self.apply_shadow(&mut pic, path)
    }

    /// `in_call_order`: a placeholder this object fills moves to the front of the slide's z-order,
    /// as upstream writes a defineSlideMaster slide's objects in call order (src/gen-xml.ts:106)
    /// while `add_slide` cloned the placeholders first.
    fn apply(&self, slide: &mut Canvas<'_, '_>, media: &[&[u8]], targets: &HashMap<i64, LinkTarget>, path: &str, in_call_order: bool) -> Result<()> {
        if self.kind == "picture" {
            return self.apply_picture(slide, media, targets, path);
        }
        let mut shape = if let Some(ph) = &self.placeholder {
            let p = format!("{path}/placeholder");
            let Canvas::Slide(slide) = slide else { return Err(invalid(&p, "layout object cannot target a placeholder")) };
            let mut found = None;
            for s in slide.as_slide().placeholders() {
                if placeholder(&s).at(&p)?.is_some_and(|info| ph.matches(&info)) {
                    found = Some(s.path().clone());
                    break;
                }
            }
            let id = found.ok_or_else(|| error("PlaceholderNotFound", &p, "missing slide placeholder"))?;
            let mut shape = slide.shape_mut(&id).at(&p)?;
            if in_call_order {
                shape.bring_to_front().at(&p)?;
            }
            if let Some(r) = &self.rect {
                shape.set_rect(rectangle(r)).at(&format!("{path}/rect"))?;
            }
            if let Some(g) = &self.geometry {
                shape.set_preset(g.preset.0).at(&format!("{path}/geometry"))?;
            }
            shape
        } else {
            let r = self.rect.as_ref().expect("validated rectangle");
            let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
            let preset = self.geometry.as_ref().expect("validated geometry").preset.0;
            if self.text_box == Some(true) {
                let mut shape = match slide { Canvas::Slide(s) => s.add_text_box(rect, ""), Canvas::Layout(l) => l.add_text_box(rect, "") }.at(path)?;
                shape.set_preset(preset).at(&format!("{path}/geometry"))?;
                shape
            } else {
                match slide { Canvas::Slide(s) => s.add_shape(rect, preset), Canvas::Layout(l) => l.add_shape(rect, preset) }.at(path)?
            }
        };
        self.apply_frame(&mut shape, path)?;
        if let Some(adj) = self.geometry.as_ref().and_then(|g| g.adj.as_ref()) {
            for (i, (name, value)) in adj.iter().enumerate() {
                shape.set_adjustment(name, *value).at(&format!("{path}/geometry/adj/{i}"))?;
            }
        }
        if let Some(fill) = &self.fill {
            shape.set_fill(match fill {
                Fill::None(_) => ShapeFill::NoFill,
                Fill::Solid(c) => ShapeFill::Solid(c.spec(path)?),
            }).at(&format!("{path}/fill"))?;
        }
        if let Some(line) = &self.line {
            let end = |end: Option<Token<ooxml_schema::dml::LineEndValues>>| {
                end.map(|v| LineEnd { kind: Some(v.0), ..LineEnd::default() })
            };
            // An empty line is a bare `a:ln` (PptxGenJS v4.0.1 src/gen-xml.ts:507-515).
            shape.set_line(Some(&LineSpec {
                width: line.w.map(|w| w.0 as i32),
                fill: line.solid.as_ref().map(|c| c.spec(path)).transpose()?.map(RunFill::Solid),
                dash: line.dash.map(|v| v.0), head: end(line.head), tail: end(line.tail),
                ..LineSpec::default()
            })).at(&format!("{path}/line"))?;
        }
        if let Some(link) = &self.link {
            let p = format!("{path}/link");
            let spec = link.spec(targets, &p, false)?;
            shape.set_action(LinkEvent::Click, Some(&spec)).at(&p)?;
        }
        self.apply_shadow(&mut shape, path)?;
        // An empty pic/chart/tbl/media slot is cloned without a body; upstream writes one (src/gen-xml.ts:390-500).
        let mut body = shape.text_body_mut_or_insert().at(path)?;
        if let Some(anchor) = self.body.anchor {
            body.set_anchor(Some(anchor.0)).at(&format!("{path}/body/anchor"))?;
        }
        if let Some(insets) = self.body.insets {
            let [left, top, right, bottom] = insets.map(|v| Some(v.0 as i32));
            body.set_insets(Some(Insets { left, top, right, bottom })).at(&format!("{path}/body/insets"))?;
        }
        if let Some(wrap) = &self.body.wrap {
            body.set_wrap(Some(matches!(wrap, Wrap::Square))).at(&format!("{path}/body/wrap"))?;
        }
        if let Some(fit) = &self.body.autofit {
            body.set_autofit(Some(match fit {
                Fit::None => AutofitSpec::None,
                Fit::Normal => AutofitSpec::Normal { font_scale: None, line_space_reduction: None },
                Fit::Shape => AutofitSpec::Shape,
            })).at(&format!("{path}/body/autofit"))?;
        }
        write_paragraphs(&mut body, &self.paragraphs, targets, path)
    }
}

/// Preserve the M1 agreement check for adjacent cells within a row.
/// Independent edge writes allow different top and bottom borders across rows.
fn same_border(a: &Option<BorderLine>, b: &Option<BorderLine>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.w.0 == y.w.0
                && x.dash.is_some() == y.dash.is_some()
                && match (&x.solid.rgb, &y.solid.rgb, x.solid.scheme, y.solid.scheme) {
                    (Some(r), Some(s), None, None) => r.eq_ignore_ascii_case(s),
                    (None, None, Some(p), Some(q)) => p.0 == q.0,
                    _ => false,
                }
                && x.solid.alpha.is_none()
                && y.solid.alpha.is_none()
        }
        _ => false,
    }
}

/// Paragraph and run checks shared by shapes and table cells.
fn validate_paragraphs(paragraphs: &[Paragraph], total: usize, path: &str) -> Result<()> {
    for (i, para) in paragraphs.iter().enumerate() {
        let p = format!("{path}/paragraphs/{i}");
        if let Some(b) = &para.bullet {
            b.spec(&format!("{p}/bullet"))?;
        }
        if let Some(s) = &para.line_spacing {
            s.spacing(&format!("{p}/lineSpacing"))?;
        }
        if let Some(s) = &para.space_before {
            s.spacing(&format!("{p}/spaceBefore"))?;
        }
        if let Some(s) = &para.space_after {
            s.spacing(&format!("{p}/spaceAfter"))?;
        }
        if let Some(stops) = &para.tab_stops
            && stops.len() > 32 {
            return Err(error("ValueOutOfRange", &format!("{p}/tabStops"), "at most 32 tab stops"));
        }
        if let Some(end) = &para.end_para
            && end.lang.is_empty() {
            return Err(invalid(&format!("{p}/endPara/lang"), "expected a non-empty language"));
        }
        for (j, run) in para.runs.iter().enumerate() {
            if run.text.contains(['\r', '\n']) {
                return Err(invalid(&format!("{p}/runs/{j}/text"), "line break in run"));
            }
            for (c, key) in [(&run.color, "color"), (&run.highlight, "highlight"), (&run.u_fill, "uFill")] {
                if let Some(c) = c {
                    c.spec(&format!("{p}/runs/{j}/{key}"))?;
                }
            }
            if let Some(link) = &run.link {
                link.check(total, &format!("{p}/runs/{j}/link"))?;
            }
        }
    }
    Ok(())
}

/// Paragraph and run writes shared by shapes and table cells.
fn write_paragraphs(body: &mut TextBodyMut<'_>, paragraphs: &[Paragraph], targets: &HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
    for (i, para) in paragraphs.iter().enumerate() {
        let p = format!("{path}/paragraphs/{i}");
        let mut out = if i == 0 { body.paragraph_mut(0) } else { body.add_paragraph("") }.at(&p)?;
        while out.run_count().at(&p)? > 0 {
            out.remove_run(0).at(&p)?;
        }
        if let Some(a) = para.align {
            out.align(a.0).at(&format!("{p}/align"))?;
        }
        if let Some(l) = para.level {
            out.level(l.0 as i32).at(&format!("{p}/level"))?;
        }
        if let Some(s) = &para.line_spacing {
            out.line_spacing(s.spacing(&format!("{p}/lineSpacing"))?).at(&format!("{p}/lineSpacing"))?;
        }
        if let Some(s) = &para.space_before {
            out.space_before(s.spacing(&format!("{p}/spaceBefore"))?).at(&format!("{p}/spaceBefore"))?;
        }
        if let Some(s) = &para.space_after {
            out.space_after(s.spacing(&format!("{p}/spaceAfter"))?).at(&format!("{p}/spaceAfter"))?;
        }
        if let Some(stops) = &para.tab_stops {
            let stops: Vec<TabStop> = stops.iter()
                .map(|s| TabStop { position: s.pos.0 as i32, alignment: s.algn.0 })
                .collect();
            out.tab_stops(&stops).at(&format!("{p}/tabStops"))?;
        }
        if let Some(b) = &para.bullet {
            out.bullet(b.spec(&format!("{p}/bullet"))?).at(&format!("{p}/bullet"))?;
        }
        if let Some(m) = para.mar_l {
            out.margin_left(m.0 as i32).at(&format!("{p}/marL"))?;
        }
        if let Some(v) = para.indent {
            out.indent(v.0 as i32).at(&format!("{p}/indent"))?;
        }
        // Index of the next written `a:r`: an empty unlinked run with a break writes no run.
        let mut written = 0;
        for (j, run) in para.runs.iter().enumerate() {
            let r = format!("{p}/runs/{j}");
            if run.break_before.is_some() {
                out.add_break().at(&format!("{r}/breakBefore"))?;
                if run.text.is_empty() && run.link.is_none() {
                    continue;
                }
            }
            out.add_run(&run.text).at(&format!("{r}/text"))?;
            let color = run.color.as_ref().map(|c| c.spec(&r)).transpose()?;
            let highlight = run.highlight.as_ref().map(|c| c.spec(&format!("{r}/highlight"))).transpose()?;
            let u_fill = run.u_fill.as_ref().map(|c| c.spec(&format!("{r}/uFill"))).transpose()?;
            out.run_mut(written).at(&r)?.format(&RunFormat {
                size: run.sz.map(|v| Set(v.0 as i32)),
                bold: run.b.map(Set), italic: run.i.map(Set), underline: run.u.map(|v| Set(v.0)),
                strike: run.strike.map(|v| Set(v.0)),
                baseline: run.baseline.map(|v| Set(DmlPercent::Thousandths(v.0 as i32))),
                spacing: run.spc.map(|v| Set(v.0 as i32)),
                kerning: run.kern.map(|v| Set(v.0 as i32)),
                // PptxGenJS v4.0.1 src/gen-xml.ts:996-999 writes fontFace to all three scripts.
                latin: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
                east_asian: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
                complex_script: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
                fill: color.map(|c| Set(RunFill::Solid(c))),
                highlight: highlight.map(Set),
                underline_fill: u_fill.map(|c| Set(UnderlineFill::Solid(c))),
                ..RunFormat::default()
            }).at(&r)?;
            if let Some(link) = &run.link {
                let p = format!("{r}/link");
                let spec = link.spec(targets, &p, true)?;
                out.run_mut(written).at(&r)?.set_link(LinkEvent::Click, Some(&spec)).at(&p)?;
            }
            written += 1;
        }
        if let Some(end) = &para.end_para {
            let font = || end.font.clone().map(|s| Set(FontRef::Typeface(s)));
            out.end_format(&RunFormat {
                lang: Some(Set(end.lang.clone())),
                size: end.sz.map(|v| Set(v.0 as i32)),
                latin: font(), east_asian: font(), complex_script: font(),
                ..RunFormat::default()
            }).at(&format!("{p}/endPara"))?;
        }
    }
    Ok(())
}

impl TableCell {
    fn width(&self) -> usize { self.colspan.as_ref().map_or(1, |n| n.0 as usize) }
    fn height(&self) -> usize { self.rowspan.as_ref().map_or(1, |n| n.0 as usize) }
}

impl Table {
    fn validate(&self, total: usize, path: &str) -> Result<()> {
        if self.kind != "table" {
            return Err(invalid(&format!("{path}/kind"), "expected table"));
        }
        if self.rows.is_empty() {
            return Err(invalid(&format!("{path}/rows"), "expected at least one row"));
        }
        let cols = self.grid.len();
        if self.rows[0].cells.is_empty() {
            return Err(invalid(&format!("{path}/rows/0/cells"), "empty first row"));
        }
        if !(1..=1000).contains(&cols) || self.rows[0].cells.iter().map(TableCell::width).sum::<usize>() != cols {
            return Err(invalid(&format!("{path}/grid"), "expected 1..1000 columns matching first row"));
        }
        if self.rows.len() > 1000 || self.rows.len() * cols > 10_000 {
            return Err(invalid(&format!("{path}/rows"), "table exceeds 1000 rows or 10000 physical cells"));
        }
        if self.row_heights.len() != self.rows.len() {
            return Err(invalid(&format!("{path}/rowHeights"), "rowHeights length differs from row count"));
        }
        self.visit(path, |_, _, cell, cp| {
            validate_paragraphs(&cell.paragraphs, total, cp)?;
            if let Some(fill) = &cell.fill {
                fill.spec(&format!("{cp}/fill"))?;
            }
            for (side, line) in [("left", &cell.borders.left), ("top", &cell.borders.top),
                ("right", &cell.borders.right), ("bottom", &cell.borders.bottom)] {
                if let Some(l) = line {
                    l.line(&format!("{cp}/borders/{side}"))?;
                }
            }
            Ok(())
        })
    }

    // Compact rows omit covered cells. Track the first free row per column.
    fn visit(&self, path: &str, mut f: impl FnMut(usize, usize, &TableCell, &str) -> Result<()>) -> Result<()> {
        let mut until = vec![0; self.grid.len()];
        for (r, row) in self.rows.iter().enumerate() {
            let rp = format!("{path}/rows/{r}/cells");
            let mut c = 0;
            for (i, cell) in row.cells.iter().enumerate() {
                let cp = format!("{rp}/{i}");
                let start = c;
                while c < until.len() && until[c] > r { c += 1; }
                let end = c + cell.width();
                if end > until.len() || until[c..end].iter().any(|&n| n > r) {
                    return Err(invalid(&format!("{cp}/colspan"), "overlapping or excess columns"));
                }
                if r + cell.height() > self.rows.len() {
                    return Err(invalid(&format!("{cp}/rowspan"), "span exceeds rows"));
                }
                if i > 0 && start == c && !same_border(&row.cells[i - 1].borders.right, &cell.borders.left) {
                    return Err(invalid(&format!("{cp}/borders/left"), "shared edge differs from neighbour cell"));
                }
                until[c..end].fill(r + cell.height());
                f(r, c, cell, &cp)?;
                c = end;
            }
            if until[c..].iter().any(|&n| n <= r) {
                return Err(invalid(&rp, "incomplete row"));
            }
        }
        Ok(())
    }

    fn apply(&self, slide: &mut SlideMut<'_>, targets: &HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
        let r = &self.rect;
        let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
        // PptxGenJS v4.0.1 writes a 0 EMU frame on named layouts (ADR-0037 #990 note);
        // add_table needs a column of at least 1 EMU, and set_rect below restores the frame.
        let sized = Rect { cx: rect.cx.max(self.grid.len() as i64), ..rect };
        let mut shape = slide.add_table(sized, self.rows.len(), self.grid.len()).at(path)?;
        {
            let mut table = shape.table_mut().at(path)?;
            for (c, w) in self.grid.iter().enumerate() {
                table.set_column_width(c, w.0).at(&format!("{path}/grid/{c}"))?;
            }
            for (r, h) in self.row_heights.iter().enumerate() {
                table.set_row_height(r, h.0).at(&format!("{path}/rowHeights/{r}"))?;
            }
        }
        shape.set_rect(rect).at(&format!("{path}/rect"))?;
        self.visit(path, |r, c, cell, cp| {
            if cell.width() > 1 || cell.height() > 1 {
                shape.table_mut().at(cp)?.merge(r, c, r + cell.height() - 1, c + cell.width() - 1).at(cp)?;
            }
            write_paragraphs(&mut shape.table_cell_mut(r, c).at(cp)?, &cell.paragraphs, targets, cp)?;
            let mut table = shape.table_mut().at(cp)?;
            if let Some(anchor) = cell.anchor {
                table.set_anchor(r, c, Some(anchor.0.as_str())).at(&format!("{cp}/anchor"))?;
            }
            if let Some(fill) = &cell.fill {
                let fp = format!("{cp}/fill");
                table.set_solid_fill(r, c, &fill.spec(&fp)?).at(&fp)?;
            }
            for (side, value) in [(Side::Left, cell.margins[0].0), (Side::Top, cell.margins[1].0),
                (Side::Right, cell.margins[2].0), (Side::Bottom, cell.margins[3].0)] {
                table.set_margin(r, c, side, Some(value)).at(&format!("{cp}/margins"))?;
            }
            for (name, edge, line) in [
                ("top", Edge::Top, &cell.borders.top), ("bottom", Edge::Bottom, &cell.borders.bottom),
                ("left", Edge::Left, &cell.borders.left), ("right", Edge::Right, &cell.borders.right),
            ] {
                let bp = format!("{cp}/borders/{name}");
                let line = match line {
                    None => TableLine::None,
                    Some(l) => l.line(&bp)?,
                };
                // PptxGenJS v4.0.1 src/gen-objects.ts:793 gives every addTable cell a border
                // array, so src/gen-xml.ts:346-362 writes all four edges in full.
                table.set_cell_edge_full(r, c, edge, &line).at(&bp)?;
            }
            Ok(())
        })
    }
}

/// Where a slide goes among sections (ADR-0037 §4b).
enum Join {
    /// Outside every section.
    Outside,
    /// The deck's last existing section (loaded decks only).
    Last,
    /// The plan's new section with this index.
    New(usize),
}

/// ADR-0037 §4b keeps ADR-0012 §5's invariant: slides outside sections form
/// a leading run (they land in the implicit `Default Section` once sections
/// exist), slides joining the last existing section come next, and
/// sectioned new slides address non-decreasing plan indices, so no slide is
/// ever reordered. `existing` is the deck's section list (empty on a blank
/// deck).
fn section_of(plan: &Plan, existing: &[Section], slide: &Slide, index: usize) -> Result<Join> {
    let path = format!("/slides/{index}/section");
    let Some(sel) = &slide.section else {
        // add_slide would silently append to the last existing section.
        if !existing.is_empty() {
            return Err(invalid(&path, "slide must join a section on a deck with sections"));
        }
        return Ok(Join::Outside);
    };
    match (sel.new_index, sel.existing) {
        (Some(n), None) => {
            if sel.name.is_some() {
                return Err(invalid(&format!("{path}/name"), "name needs an existing section"));
            }
            if n >= plan.sections.len() {
                return Err(invalid(&format!("{path}/new"), "new section index out of range"));
            }
            Ok(Join::New(n))
        }
        (None, Some(k)) => {
            let Some(name) = &sel.name else {
                return Err(invalid(&path, "existing section needs a name"));
            };
            let Some(last) = existing.len().checked_sub(1) else {
                return Err(error("SectionMismatch", &format!("{path}/existing"), "deck has no existing sections"));
            };
            if k != last {
                return Err(error("SectionMismatch", &format!("{path}/existing"), "only the last existing section can take new slides"));
            }
            if existing[k].name != *name {
                return Err(error("SectionMismatch", &format!("{path}/name"), "section name differs from deck"));
            }
            Ok(Join::Last)
        }
        _ => Err(invalid(&path, "expected exactly one of new and existing")),
    }
}

fn rectangle(r: &BoxRect) -> Rect {
    Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 }
}

fn create_layouts(pres: &mut Presentation, defs: &[Definition], info: &DeckInfo, media: &[&[u8]], kinds: &[MediaKind], total: usize) -> Result<Vec<LayoutInfo>> {
    if defs.is_empty() { return Ok(vec![]); }
    let mut names: std::collections::HashSet<_> = info.masters.iter().flat_map(|m| &m.layouts).map(|l| &l.name).collect();
    let mut parts = Vec::new();
    for (i, def) in defs.iter().enumerate() {
        let p = format!("/layouts/{i}");
        if def.name.is_empty() || !names.insert(&def.name) {
            return Err(invalid(&format!("{p}/name"), "expected unique non-empty layout name"));
        }
        let layout = pres.add_layout(0, &def.name).at(&format!("{p}/name"))?;
        parts.push(part(&layout.part));
        let mut out = pres.layout_mut(&layout).at(&p)?;
        let b = format!("{p}/background");
        if let Some(bg) = &def.background {
            let fill = match bg {
                Background::Solid(c) => SlideBackground::Solid(c.spec(&format!("{b}/solid"))?),
                Background::Image(m) if kinds.get(m.media) == Some(&MediaKind::Svg) =>
                    return Err(error("UnsupportedImage", &format!("{b}/image/media"), "svg backgrounds are unsupported")),
                Background::Image(m) => SlideBackground::Picture(media.get(m.media)
                    .ok_or_else(|| invalid(&format!("{b}/image/media"), "media index out of range"))?.to_vec()),
            };
            out.set_background(Some(fill)).at(&b)?;
        }
        for (j, obj) in def.objects.iter().enumerate() {
            let q = format!("{p}/objects/{j}");
            if obj.placeholder.is_some() { return Err(invalid(&format!("{q}/placeholder"), "fixed object required")); }
            obj.validate(&[], &mut [], kinds, total, &q)?;
            obj.apply(&mut Canvas::Layout(&mut out), media, &HashMap::new(), &q, false)?;
        }
        let mut slots = std::collections::HashSet::new();
        for (j, slot) in def.placeholders.iter().enumerate() {
            let q = format!("{p}/placeholders/{j}");
            if slot.name.is_empty() || !slots.insert(&slot.name) {
                return Err(invalid(&format!("{q}/name"), "expected unique non-empty placeholder name"));
            }
            let kind = match slot.kind.as_str() {
                "title" => PlaceholderKind::Title,
                "body" => PlaceholderKind::Body,
                "pic" => PlaceholderKind::Picture,
                "chart" => PlaceholderKind::Chart,
                "tbl" => PlaceholderKind::Table,
                "media" => PlaceholderKind::Media,
                _ => return Err(invalid(&format!("{q}/kind"), "unknown placeholder kind")),
            };
            if slot.paragraphs.is_empty() {
                out.add_placeholder(kind, rectangle(&slot.rect), Some(&slot.name), slot.prompt.as_deref()).at(&q)?;
                continue;
            }
            // Layout placeholders carry no links (nothing resolves their targets).
            for (i, para) in slot.paragraphs.iter().enumerate() {
                if let Some(j) = para.runs.iter().position(|r| r.link.is_some()) {
                    return Err(invalid(&format!("{q}/paragraphs/{i}/runs/{j}/link"), "layout placeholder runs take no link"));
                }
            }
            validate_paragraphs(&slot.paragraphs, total, &q)?;
            // An empty prompt keeps hasCustomPrompt; the paragraphs then replace its text.
            let mut shape = out.add_placeholder(kind, rectangle(&slot.rect), Some(&slot.name), slot.prompt.as_ref().map(|_| "")).at(&q)?;
            write_paragraphs(&mut shape.text_body_mut().at(&q)?, &slot.paragraphs, &HashMap::new(), &q)?;
        }
        if let Some(sn) = &def.slide_number {
            let q = format!("{p}/slideNumber");
            let shape = out.add_slide_number(rectangle(&sn.rect)).at(&q)?;
            format_number(shape, sn, &q)?;
        }
    }
    // Read actual indices allocated against master 0, keeping existing indices frozen.
    let mut added: HashMap<_, _> = facts(pres, String::new())?.masters.into_iter().take(1)
        .flat_map(|m| m.layouts).map(|l| (l.part.clone(), l)).collect();
    parts.iter().map(|p| added.remove(p).ok_or_else(|| invalid("/layouts", "missing new layout"))).collect()
}

fn resolve<'a>(info: &'a DeckInfo, defined: &'a [LayoutInfo], total: usize, media: &[MediaKind], slide: &mut Slide, path: &str) -> Result<&'a LayoutRef> {
    let layout = match &slide.layout {
        Layout::Defined(i) => defined.get(*i).ok_or_else(|| invalid(&format!("{path}/layout/defined"), "layout index out of range"))?,
        Layout::Existing(e) => {
            let mismatch = |field: &str| error("LayoutMismatch", &format!("{path}/layout/existing/{field}"), "layout reference differs from deck");
            let master = info.masters.get(e.master).ok_or_else(|| mismatch("master"))?;
            let layout = master.layouts.get(e.layout).ok_or_else(|| mismatch("layout"))?;
            if layout.name != e.name { return Err(mismatch("name")); }
            if layout.part != e.part { return Err(mismatch("part")); }
            layout
        }
    };
    match &slide.background {
        Some(Background::Solid(c)) => { c.spec(&format!("{path}/background/solid"))?; }
        Some(Background::Image(m)) if media.get(m.media) == Some(&MediaKind::Svg) =>
            return Err(error("UnsupportedImage", &format!("{path}/background/image/media"), "svg backgrounds are unsupported")),
        Some(Background::Image(m)) if m.media >= media.len() =>
            return Err(invalid(&format!("{path}/background/image/media"), "media index out of range")),
        _ => {}
    }
    if let Some(Some(sn)) = &slide.slide_number
        && let Some(c) = &sn.run.color {
        c.spec(&format!("{path}/slideNumber/run/color"))?;
    }
    // Different selectors can identify the same layout placeholder.
    let mut used = vec![false; layout.placeholders.len()];
    for (i, obj) in slide.objects.iter_mut().enumerate() {
        let op = format!("{path}/objects/{i}");
        match obj.typed_mut(&op)? {
            TypedObject::Shape(shape) => {
                // add_slide regenerates shape names. Bind session names to the
                // actual type/idx allocated by add_placeholder before cloning.
                if let Some(ph) = &mut shape.placeholder
                    && let Some(name) = ph.name.take() {
                    let p = format!("{op}/placeholder/name");
                    if !matches!(slide.layout, Layout::Defined(_)) || ph.r#type.is_some() || ph.idx.is_some() {
                        return Err(invalid(&p, "name alone requires a defined layout"));
                    }
                    let slot = layout.placeholders.iter().find(|s| s.name == name && s.r#type != "sldNum")
                        .ok_or_else(|| error("PlaceholderNotFound", &p, "unknown placeholder name"))?;
                    ph.r#type = ooxml_schema::pml::PlaceholderValues::parse(&slot.r#type).map(Token);
                    ph.idx = slot.idx;
                }
                shape.validate(&layout.placeholders, &mut used, media, total, &op)?;
            }
            TypedObject::Table(table) => table.validate(total, &op)?,
        }
    }
    Ok(&layout.layout)
}

fn apply_slide_number(slide: &mut SlideMut<'_>, sn: &SlideNumber, path: &str) -> Result<()> {
    let r = &sn.rect;
    let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
    format_number(slide.add_slide_number(Some(rect)).at(path)?, sn, path)
}

fn format_number(mut shape: ShapeMut<'_>, sn: &SlideNumber, path: &str) -> Result<()> {
    // PptxGenJS v4.0.1 src/gen-xml.ts:713 writes `prstGeom rect` on every slide number.
    shape.set_preset(ooxml_schema::dml::ShapeTypeValues::Rectangle).at(path)?;
    let mut body = shape.text_body_mut().at(path)?;
    if let Some(anchor) = sn.body.anchor {
        body.set_anchor(Some(anchor.0)).at(&format!("{path}/body/anchor"))?;
    }
    if let Some(insets) = sn.body.insets {
        let [left, top, right, bottom] = insets.map(|v| Some(v.0 as i32));
        body.set_insets(Some(Insets { left, top, right, bottom })).at(&format!("{path}/body/insets"))?;
    }
    let mut para = body.paragraph_mut(0).at(path)?;
    para.align(sn.align.0).at(&format!("{path}/align"))?;
    let run = &sn.run;
    if run.sz.is_some() || run.b.is_some() || run.color.is_some() || run.font.is_some() {
        let color = run.color.as_ref().map(|c| c.spec(&format!("{path}/run/color"))).transpose()?;
        // The new paragraph holds one field; its cached text sets the range.
        let len = para.as_ref().at(path)?.text().chars().count();
        para.format_range(0, len, &RunFormat {
            size: run.sz.map(|v| Set(v.0 as i32)),
            bold: run.b.map(Set),
            // PptxGenJS v4.0.1 src/gen-xml.ts:737 applies fontFace to all three scripts.
            latin: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
            east_asian: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
            complex_script: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
            fill: color.map(|c| Set(RunFill::Solid(c))),
            ..RunFormat::default()
        }).at(&format!("{path}/run"))?;
    }
    // PptxGenJS v4.0.1 src/gen-xml.ts:747 closes the number's paragraph with `<a:endParaRPr lang="en-US"/>`.
    para.end_format(&RunFormat { lang: Some(Set("en-US".into())), ..RunFormat::default() }).at(path)?;
    Ok(())
}

/// Restyle a blank deck's master 0 to PptxGenJS 4.0.1's output (ADR-0037
/// M1 unit 17): the built-in template's theme colours (`src/gen-xml.ts:1770`)
/// and body level sizes (`src/gen-xml.ts:1639-1649`) differ from what `new
/// pptxgen()` writes, so text that inherits them would render differently.
/// Loaded decks keep their own styles and are never touched here.
fn blank_defaults(pres: &mut Presentation) -> Result<()> {
    {
        let mut theme = pres.master_theme_mut(0).at("/presentation")?;
        // dk1 (sysClr windowText/000000) and lt1 (sysClr window/FFFFFF)
        // already equal the template's and are left unwritten.
        for (slot, rgb) in [
            (ThemeColorSlot::Dk2, [0x44, 0x54, 0x6A]),
            (ThemeColorSlot::Lt2, [0xE7, 0xE6, 0xE6]),
            (ThemeColorSlot::Accent1, [0x44, 0x72, 0xC4]),
            (ThemeColorSlot::Accent2, [0xED, 0x7D, 0x31]),
            (ThemeColorSlot::Accent3, [0xA5, 0xA5, 0xA5]),
            (ThemeColorSlot::Accent4, [0xFF, 0xC0, 0x00]),
            (ThemeColorSlot::Accent5, [0x5B, 0x9B, 0xD5]),
            (ThemeColorSlot::Accent6, [0x70, 0xAD, 0x47]),
            (ThemeColorSlot::Hlink, [0x05, 0x63, 0xC1]),
            (ThemeColorSlot::FolHlink, [0x95, 0x4F, 0x72]),
        ] {
            theme.set_color(slot, ThemeColor::Rgb(rgb)).at("/presentation")?;
        }
    }
    // title (4400) and other (1800) already equal PptxGenJS's and are untouched.
    for (level, size) in [
        (1, 3200),
        (2, 2800),
        (3, 2400),
        (4, 2000),
        (5, 2000),
        (6, 2000),
        (7, 2000),
        (8, 2000),
        (9, 2000),
    ] {
        pres.set_master_text_size(0, TextStyleKind::Body, level, size).at("/presentation")?;
    }
    Ok(())
}

/// Validate a complete plan before applying it to a private presentation.
///
/// `compressed` selects the ZIP method for parts the build writes (`None`
/// keeps `to_bytes()`); see ADR-0037 M1 unit 4.
pub fn build(base: Option<&[u8]>, text: &str, compressed: Option<bool>) -> Result<Vec<u8>> {
    build_with_media(base, text, compressed, &[])
}

/// The sum of the media lengths; `None` on overflow (wasm32 wraps at 4 GiB).
fn checked_total(mut lens: impl Iterator<Item = usize>) -> Option<usize> {
    lens.try_fold(0usize, usize::checked_add)
}

/// Splits the concatenated media buffer by the plan's `media` lengths and
/// checks each item's magic number against its declared kind (ADR-0037 §2).
fn split_media<'a>(plan: &Plan, blob: &'a [u8]) -> Result<Vec<&'a [u8]>> {
    if checked_total(plan.media.iter().map(|m| m.len.0 as usize)) != Some(blob.len()) {
        return Err(invalid("/media", "media lengths do not match the byte buffer"));
    }
    let mut rest = blob;
    let mut items = Vec::with_capacity(plan.media.len());
    for (i, m) in plan.media.iter().enumerate() {
        let (item, tail) = rest.split_at(m.len.0 as usize);
        if !m.kind.matches(item) {
            return Err(error("MediaKindMismatch", &format!("/media/{i}/kind"), "bytes do not match the declared kind"));
        }
        items.push(item);
        rest = tail;
    }
    Ok(items)
}

/// [`build`] with the plan's media: the items concatenated in plan order.
pub fn build_with_media(base: Option<&[u8]>, text: &str, compressed: Option<bool>, blob: &[u8]) -> Result<Vec<u8>> {
    let mut plan = parse(text)?;
    let media = split_media(&plan, blob)?;
    let kinds: Vec<MediaKind> = plan.media.iter().map(|m| m.kind).collect();
    let created = timestamp(&plan.created).ok_or_else(|| invalid("/created", "expected UTC timestamp since 1970"))?;
    let slide_size = plan.presentation.slide_size.as_ref().map(|s| (s.cx.0, s.cy.0));
    let hash = base.map(digest);
    if hash.as_ref() != plan.base.as_ref().map(|b| &b.sha256) {
        let path = if plan.base.is_some() { "/base/sha256" } else { "/base" };
        return Err(error("BaseMismatch", path, "base fingerprint mismatch"));
    }
    let mut pres = match base {
        Some(bytes) => Presentation::from_bytes(bytes.to_vec()).at("/base")?,
        None => {
            let mut pres = Presentation::new_with(NewOptions { created, slide_size })
                .at("/presentation/slideSize")?;
            blank_defaults(&mut pres)?;
            pres
        }
    };
    let info = facts(&mut pres, hash.unwrap_or_default())?;
    if base.is_some() && slide_size.is_some_and(|size| size != (info.slide_size.cx, info.slide_size.cy)) {
        return Err(error("PresentationSizeOnLoad", "/presentation/slideSize", "loaded deck size cannot change"));
    }
    let total = info.slide_count + plan.slides.len();
    if base.is_some() && plan.presentation.theme_fonts.is_some() {
        return Err(error("ThemeOnLoad", "/presentation/themeFonts", "loaded deck theme cannot change"));
    }
    if let Some(fonts) = &plan.presentation.theme_fonts {
        for (key, value) in [("major", &fonts.major), ("minor", &fonts.minor)] {
            if value.as_deref() == Some("") {
                return Err(invalid(&format!("/presentation/themeFonts/{key}"), "expected non-empty typeface"));
            }
        }
    }
    // A new section may not reuse an existing name (§4b); duplicates among
    // new sections stay allowed, as on a blank deck.
    for (k, section) in plan.sections.iter().enumerate() {
        if info.sections.iter().any(|existing| existing.name == section.title) {
            return Err(invalid(&format!("/sections/{k}/title"), "title equals an existing section name"));
        }
    }
    let (mut joined, mut floor, mut new_seen) = (false, 0, false);
    let mut joins_last = vec![];
    for (i, slide) in plan.slides.iter().enumerate() {
        let join = section_of(&plan, &info.sections, slide, i)?;
        // §4b: on a sectioned base every new slide starts in the last existing
        // section; `add_section` then splits it, so new sections land at the end.
        joins_last.push(!info.sections.is_empty() && !matches!(join, Join::Outside));
        match join {
            Join::Outside if joined => return Err(invalid(&format!("/slides/{i}/section"), "slide after sectioned slides must join a section")),
            Join::Outside => {}
            Join::Last if new_seen => return Err(invalid(&format!("/slides/{i}/section/existing"), "section order would reorder slides")),
            Join::Last => joined = true,
            Join::New(n) => {
                if n < floor {
                    return Err(invalid(&format!("/slides/{i}/section/new"), "section order would reorder slides"));
                }
                (joined, floor, new_seen) = (true, n, true);
            }
        }
    }
    let defined = create_layouts(&mut pres, &plan.layouts, &info, &media, &kinds, total)?;
    let layouts = plan.slides.iter_mut().enumerate().map(|(i, s)| resolve(&info, &defined, total, &kinds, s, &format!("/slides/{i}")))
        .collect::<Result<Vec<_>>>()?;

    // resolve checked every svg index and restricted it to pictures. Only
    // apply_picture runs the full SVG checks, so every SVG must reach it.
    if kinds.contains(&MediaKind::Svg) {
        let mut referenced = vec![false; kinds.len()];
        let slide_svgs = plan.slides.iter().flat_map(|s| &s.objects).filter_map(|o| match o.decoded() {
            TypedObject::Shape(shape) => shape.svg,
            TypedObject::Table(_) => None,
        });
        for index in slide_svgs.chain(plan.layouts.iter().flat_map(|l| &l.objects).filter_map(|o| o.svg)) {
            referenced[index] = true;
        }
        for (i, kind) in kinds.iter().enumerate() {
            if *kind == MediaKind::Svg && !referenced[i] {
                return Err(invalid(&format!("/media/{i}"), "unreferenced svg media item"));
            }
        }
    }

    let props = plan.presentation.props;
    let mut assigned = false;
    for (key, value) in [("title", props.title), ("subject", props.subject), ("author", props.author),
                         ("company", props.company), ("revision", props.revision)] {
        if let Some(value) = value {
            assigned = true;
            match key {
                "company" => pres.set_app_text_property(key, &value),
                "author" => pres.set_core_text_property("creator", &value),
                _ => pres.set_core_text_property(key, &value),
            }.at(&format!("/presentation/props/{key}"))?;
        }
    }
    if let Some(rtl) = plan.presentation.rtl {
        pres.set_rtl(rtl).at("/presentation/rtl")?;
    }
    if let Some(fonts) = &plan.presentation.theme_fonts {
        let mut theme = pres.master_theme_mut(0).at("/presentation/themeFonts")?;
        if let Some(major) = &fonts.major {
            theme.set_major_font(ooxml_pptx::ThemeFonts { latin: Some(major), ..Default::default() })
                .at("/presentation/themeFonts/major")?;
        }
        if let Some(minor) = &fonts.minor {
            theme.set_minor_font(ooxml_pptx::ThemeFonts { latin: Some(minor), ..Default::default() })
                .at("/presentation/themeFonts/minor")?;
        }
    }
    if let Some(bytes) = base {
        if assigned {
            pres.set_core_text_property("modified", &plan.created).at("/created")?;
        } else if plan.layouts.is_empty() && plan.slides.is_empty() && plan.sections.is_empty() && plan.presentation.rtl.is_none() {
            return Ok(bytes.to_vec());
        }
    }
    // Every slide exists before any object is applied so that slide links,
    // including forward references, resolve against the final deck.
    for (i, (slide, layout)) in plan.slides.iter().zip(layouts).enumerate() {
        let p = format!("/slides/{i}");
        let index = pres.slide_count();
        pres.add_slide(layout, None).at(&p)?.set_hidden(slide.hidden).at(&format!("{p}/hidden"))?;
        // add_slide follows the previous slide's section, which is not the
        // last section when that one is empty (no-op when it already is).
        if joins_last[i] {
            pres.move_slide_to_section(index, info.sections.len() - 1).at(&format!("{p}/section"))?;
        }
    }
    let mut targets = HashMap::new();
    for (i, slide) in plan.slides.iter().enumerate() {
        for (j, obj) in slide.objects.iter().enumerate() {
            let path = format!("/slides/{i}/objects/{j}");
            match obj.decoded() {
                TypedObject::Shape(shape) => Shape::resolve_targets(shape.link.as_ref(), &shape.paragraphs, &mut pres, &mut targets, &path)?,
                TypedObject::Table(table) => table.visit(&path, |_, _, cell, cp| {
                    Shape::resolve_targets(None, &cell.paragraphs, &mut pres, &mut targets, cp)
                })?,
            }
        }
    }
    for (i, slide) in plan.slides.iter().enumerate() {
        let p = format!("/slides/{i}");
        let index = info.slide_count + i;
        if let Some(notes) = &slide.notes {
            let n = format!("{p}/notes");
            pres.notes_mut_or_create(index).at(&n)?.body_mut().at(&n)?.set_text(notes).at(&n)?;
        }
        let mut out = pres.slide_mut(index).at(&p)?;
        let b = format!("{p}/background");
        match &slide.background {
            Some(Background::Solid(c)) => out.set_background(Some(SlideBackground::Solid(c.spec(&b)?))).at(&b)?,
            Some(Background::Image(m)) => out.set_background(Some(SlideBackground::Picture(media[m.media].to_vec())))
                .at(&format!("{b}/image/media"))?,
            None => {}
        }
        for (j, obj) in slide.objects.iter().enumerate() {
            let op = format!("{p}/objects/{j}");
            match obj.decoded() {
                TypedObject::Shape(shape) => {
                    let in_call_order = matches!(slide.layout, Layout::Defined(_));
                    shape.apply(&mut Canvas::Slide(&mut out), &media, &targets, &op, in_call_order)?
                }
                TypedObject::Table(table) => table.apply(&mut out, &targets, &op)?,
            }
        }
        // Upstream writes the slide number after every object (gen-xml.ts:698).
        let inherited = match slide.layout {
            Layout::Defined(k) => plan.layouts[k].slide_number.as_ref(),
            Layout::Existing(_) => None,
        };
        if let Some(sn) = slide.slide_number.as_ref().map_or(inherited, Option::as_ref) {
            apply_slide_number(&mut out, sn, &format!("{p}/slideNumber"))?;
        }
    }
    // Sections in plan order, each splitting the last section at its
    // first slide; empty sections (equal boundaries) stay empty. The
    // first call also gathers leading unsectioned slides into the
    // implicit `Default Section`, as `add_section` does.
    // On a loaded deck the new slides start after the existing ones, and
    // slides joining the last existing section precede the new sections.
    let mut boundary = info.slide_count
        + plan.slides.iter().filter(|s| !matches!(&s.section, Some(sel) if sel.new_index.is_some())).count();
    for (k, section) in plan.sections.iter().enumerate() {
        pres.add_section(&section.title, boundary).at(&format!("/sections/{k}"))?;
        boundary += plan.slides.iter()
            .filter(|s| matches!(&s.section, Some(sel) if sel.new_index == Some(k))).count();
    }
    match compressed {
        None => pres.to_bytes().at(""),
        Some(c) => pres.to_bytes_with_compression(c).at(""),
    }
}

#[cfg(test)]
mod media_total_tests {
    #[test]
    fn overflow_is_none() {
        assert_eq!(super::checked_total([usize::MAX, 1].into_iter()), None);
        assert_eq!(super::checked_total([1, 2].into_iter()), Some(3));
    }
}
