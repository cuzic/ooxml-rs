use crate::plan::*;
use ooxml_core::EnumType;
use ooxml_pptx::{
    AutofitSpec, FontRef, FormatChange::Set, Insets, LayoutRef, LineSpec, LinkEvent, LinkSpec,
    LinkTarget, NewOptions, Presentation, Rect, RunFill, RunFormat, ShapeFill, ShapeRef, SlideMut,
};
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
}

#[derive(Serialize)]
pub struct LayoutInfo {
    pub part: String,
    pub name: String,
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

fn facts(pres: &mut Presentation, sha256: String) -> Result<DeckInfo> {
    let layouts = pres.layouts().at("/base")?;
    let deck = pres.deck().at("/base")?;
    let (cx, cy) = deck.slide_size().ok_or_else(|| error("UnsupportedContent", "/base", "missing slide size"))?;
    let mut masters: Vec<_> = deck.masters().iter().map(|m| Master {
        part: part(m.part().part_name()), layouts: vec![],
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
            part: part(&layout.part), name: layout.name.clone().unwrap_or_default(), placeholders, layout,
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
    fn validate(&self, layout: &LayoutInfo, used: &mut [bool], total: usize, path: &str) -> Result<()> {
        if self.kind != "shape" {
            return Err(invalid(&format!("{path}/kind"), "expected shape"));
        }
        let fields = [
            ("rect", self.rect.is_some()), ("geometry", self.geometry.is_some()),
            ("textBox", self.text_box.is_some()), ("fill", self.fill.is_some()), ("line", self.line.is_some()),
        ];
        if let Some(ph) = &self.placeholder {
            for (field, present) in fields {
                if present {
                    return Err(error("UnsupportedInUnit", &format!("{path}/{field}"), "cannot override placeholder geometry or style"));
                }
            }
            let p = format!("{path}/placeholder");
            if ph.r#type.is_none() && ph.idx.is_none() {
                return Err(invalid(&p, "expected type or idx"));
            }
            let mut matches = layout.placeholders.iter().enumerate().filter(|(_, info)| ph.matches(info));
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
            line.solid.spec(&format!("{path}/line/solid"))?;
        }
        if let Some(link) = &self.link {
            link.check(total, &format!("{path}/link"))?;
        }
        for (i, para) in self.paragraphs.iter().enumerate() {
            for (j, run) in para.runs.iter().enumerate() {
                if run.text.contains(['\r', '\n']) {
                    return Err(invalid(&format!("{path}/paragraphs/{i}/runs/{j}/text"), "line break in run"));
                }
                if let Some(c) = &run.color {
                    c.spec(&format!("{path}/paragraphs/{i}/runs/{j}/color"))?;
                }
                if let Some(link) = &run.link {
                    link.check(total, &format!("{path}/paragraphs/{i}/runs/{j}/link"))?;
                }
            }
        }
        Ok(())
    }

    fn resolve_targets(&self, pres: &mut Presentation, targets: &mut HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
        let mut one = |link: Option<&Link>, p: &str| -> Result<()> {
            if let Some(n) = link.and_then(|l| l.slide)
                && !targets.contains_key(&n) {
                let id = pres.slide((n - 1) as usize).at(&format!("{p}/slide"))?.info().slide_id;
                targets.insert(n, pres.slide_link_target(id));
            }
            Ok(())
        };
        one(self.link.as_ref(), &format!("{path}/link"))?;
        for (i, para) in self.paragraphs.iter().enumerate() {
            for (j, run) in para.runs.iter().enumerate() {
                one(run.link.as_ref(), &format!("{path}/paragraphs/{i}/runs/{j}/link"))?;
            }
        }
        Ok(())
    }

    fn apply(&self, slide: &mut SlideMut<'_>, targets: &HashMap<i64, LinkTarget>, path: &str) -> Result<()> {
        let mut shape = if let Some(ph) = &self.placeholder {
            let p = format!("{path}/placeholder");
            let mut found = None;
            for s in slide.as_slide().placeholders() {
                if placeholder(&s).at(&p)?.is_some_and(|info| ph.matches(&info)) {
                    found = Some(s.path().clone());
                    break;
                }
            }
            let id = found.ok_or_else(|| error("PlaceholderNotFound", &p, "missing slide placeholder"))?;
            slide.shape_mut(&id).at(&p)?
        } else {
            let r = self.rect.as_ref().expect("validated rectangle");
            let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
            let preset = self.geometry.as_ref().expect("validated geometry").preset.0;
            if self.text_box == Some(true) {
                let mut shape = slide.add_text_box(rect, "").at(path)?;
                shape.set_preset(preset).at(&format!("{path}/geometry"))?;
                shape
            } else {
                slide.add_shape(rect, preset).at(path)?
            }
        };
        if let Some(name) = &self.name {
            shape.set_name(name).at(&format!("{path}/name"))?;
        }
        if let Some(fill) = &self.fill {
            shape.set_fill(match fill {
                Fill::None(_) => ShapeFill::NoFill,
                Fill::Solid(c) => ShapeFill::Solid(c.spec(path)?),
            }).at(&format!("{path}/fill"))?;
        }
        if let Some(line) = &self.line {
            shape.set_line(Some(&LineSpec {
                width: Some(line.w.0 as i32), fill: Some(RunFill::Solid(line.solid.spec(path)?)),
                ..LineSpec::default()
            })).at(&format!("{path}/line"))?;
        }
        if let Some(link) = &self.link {
            let p = format!("{path}/link");
            let spec = link.spec(targets, &p, false)?;
            shape.set_action(LinkEvent::Click, Some(&spec)).at(&p)?;
        }
        let mut body = shape.text_body_mut().at(path)?;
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
        for (i, para) in self.paragraphs.iter().enumerate() {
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
            for (j, run) in para.runs.iter().enumerate() {
                let r = format!("{p}/runs/{j}");
                out.add_run(&run.text).at(&format!("{r}/text"))?;
                let color = run.color.as_ref().map(|c| c.spec(&r)).transpose()?;
                out.run_mut(j).at(&r)?.format(&RunFormat {
                    size: run.sz.map(|v| Set(v.0 as i32)),
                    bold: run.b.map(Set), italic: run.i.map(Set), underline: run.u.map(|v| Set(v.0)),
                    latin: run.font.clone().map(|s| Set(FontRef::Typeface(s))),
                    fill: color.map(|c| Set(RunFill::Solid(c))),
                    ..RunFormat::default()
                }).at(&r)?;
                if let Some(link) = &run.link {
                    let p = format!("{r}/link");
                    let spec = link.spec(targets, &p, true)?;
                    out.run_mut(j).at(&r)?.set_link(LinkEvent::Click, Some(&spec)).at(&p)?;
                }
            }
        }
        Ok(())
    }
}

fn resolve<'a>(info: &'a DeckInfo, total: usize, slide: &Slide, path: &str) -> Result<&'a LayoutRef> {
    let e = &slide.layout.existing;
    let mismatch = |field: &str| error("LayoutMismatch", &format!("{path}/layout/existing/{field}"), "layout reference differs from deck");
    let master = info.masters.get(e.master).ok_or_else(|| mismatch("master"))?;
    let layout = master.layouts.get(e.layout).ok_or_else(|| mismatch("layout"))?;
    if layout.name != e.name { return Err(mismatch("name")); }
    if layout.part != e.part { return Err(mismatch("part")); }
    // Different selectors can identify the same layout placeholder.
    let mut used = vec![false; layout.placeholders.len()];
    for (i, obj) in slide.objects.iter().enumerate() {
        obj.validate(layout, &mut used, total, &format!("{path}/objects/{i}"))?;
    }
    Ok(&layout.layout)
}

/// Validate a complete plan before applying it to a private presentation.
pub fn build(base: Option<&[u8]>, text: &str) -> Result<Vec<u8>> {
    let plan = parse(text)?;
    let created = timestamp(&plan.created).ok_or_else(|| invalid("/created", "expected UTC timestamp since 1970"))?;
    let slide_size = plan.presentation.slide_size.map(|s| (s.cx.0, s.cy.0));
    let hash = base.map(digest);
    if hash.as_ref() != plan.base.as_ref().map(|b| &b.sha256) {
        let path = if plan.base.is_some() { "/base/sha256" } else { "/base" };
        return Err(error("BaseMismatch", path, "base fingerprint mismatch"));
    }
    let mut pres = match base {
        Some(bytes) => Presentation::from_bytes(bytes.to_vec()).at("/base")?,
        None => Presentation::new_with(NewOptions { created, slide_size }).at("/presentation/slideSize")?,
    };
    let info = facts(&mut pres, hash.unwrap_or_default())?;
    if base.is_some() && slide_size.is_some_and(|size| size != (info.slide_size.cx, info.slide_size.cy)) {
        return Err(error("PresentationSizeOnLoad", "/presentation/slideSize", "loaded deck size cannot change"));
    }
    let total = info.slide_count + plan.slides.len();
    let layouts = plan.slides.iter().enumerate().map(|(i, s)| resolve(&info, total, s, &format!("/slides/{i}")))
        .collect::<Result<Vec<_>>>()?;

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
    if let Some(bytes) = base {
        if assigned {
            pres.set_core_text_property("modified", &plan.created).at("/created")?;
        } else if plan.slides.is_empty() {
            return Ok(bytes.to_vec());
        }
    }
    // Every slide exists before any object is applied so that slide links,
    // including forward references, resolve against the final deck.
    for (i, (slide, layout)) in plan.slides.iter().zip(layouts).enumerate() {
        let p = format!("/slides/{i}");
        pres.add_slide(layout, None).at(&p)?.set_hidden(slide.hidden).at(&format!("{p}/hidden"))?;
    }
    let mut targets = HashMap::new();
    for (i, slide) in plan.slides.iter().enumerate() {
        for (j, obj) in slide.objects.iter().enumerate() {
            obj.resolve_targets(&mut pres, &mut targets, &format!("/slides/{i}/objects/{j}"))?;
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
        for (j, obj) in slide.objects.iter().enumerate() {
            obj.apply(&mut out, &targets, &format!("{p}/objects/{j}"))?;
        }
    }
    pres.to_bytes().at("")
}
