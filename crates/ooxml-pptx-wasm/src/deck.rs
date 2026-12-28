use crate::plan::*;
use ooxml_core::EnumType;
use ooxml_pptx::{
    AutofitSpec, Edge, FontRef, FormatChange::Set, Insets, LayoutRef, LineSpec, NewOptions,
    Presentation, Rect, RunFill, RunFormat, ShapeFill, ShapeRef, Side, SlideMut, TextBodyMut,
    Line as TableLine,
};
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

impl Shape {
    fn validate(&self, layout: &LayoutInfo, used: &mut [bool], path: &str) -> Result<()> {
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
        validate_paragraphs(&self.paragraphs, path)
    }

    fn apply(&self, slide: &mut SlideMut<'_>, path: &str) -> Result<()> {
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
        write_paragraphs(&mut body, &self.paragraphs, path)
    }
}

/// Two sides of one shared table edge hold the same line: both none, or
/// the same width and colour. `set_border` couples both sides (ADR-0013
/// §3) while upstream keeps each cell's edges independent, so a plan whose
/// shared edges differ is refused rather than resolved by dropping a value.
fn same_border(a: &Option<BorderLine>, b: &Option<BorderLine>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.w.0 == y.w.0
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

/// Paragraph and run writes shared by shapes and table cells.
fn write_paragraphs(body: &mut TextBodyMut<'_>, paragraphs: &[Paragraph], path: &str) -> Result<()> {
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
        }
    }
    Ok(())
}

impl Table {
    fn validate(&self, path: &str) -> Result<()> {
        if self.kind != "table" {
            return Err(invalid(&format!("{path}/kind"), "expected table"));
        }
        if self.rows.is_empty() {
            return Err(invalid(&format!("{path}/rows"), "expected one row"));
        }
        if self.rows.len() != 1 {
            return Err(error("UnsupportedInUnit", &format!("{path}/rows"), "multi-row tables arrive in M2"));
        }
        let cells = &self.rows[0].cells;
        if cells.is_empty() {
            return Err(invalid(&format!("{path}/rows/0/cells"), "expected at least one cell"));
        }
        if self.grid.len() != cells.len() {
            return Err(invalid(&format!("{path}/grid"), "grid length differs from cell count"));
        }
        if self.row_heights.len() != self.rows.len() {
            return Err(invalid(&format!("{path}/rowHeights"), "rowHeights length differs from row count"));
        }
        for (c, cell) in cells.iter().enumerate() {
            let cp = format!("{path}/rows/0/cells/{c}");
            validate_paragraphs(&cell.paragraphs, &cp)?;
            for (side, line) in [("left", &cell.borders.left), ("top", &cell.borders.top),
                ("right", &cell.borders.right), ("bottom", &cell.borders.bottom)] {
                if let Some(l) = line {
                    l.line(&format!("{cp}/borders/{side}"))?;
                }
            }
        }
        for c in 0..cells.len().saturating_sub(1) {
            let next = c + 1;
            if !same_border(&cells[c].borders.right, &cells[next].borders.left) {
                return Err(invalid(
                    &format!("{path}/rows/0/cells/{next}/borders/left"),
                    "shared edge differs from neighbour cell",
                ));
            }
        }
        Ok(())
    }

    fn apply(&self, slide: &mut SlideMut<'_>, path: &str) -> Result<()> {
        let r = &self.rect;
        let rect = Rect { x: r.x.0, y: r.y.0, cx: r.cx.0, cy: r.cy.0 };
        let mut shape = slide.add_table(rect, 1, self.rows[0].cells.len()).at(path)?;
        {
            let mut table = shape.table_mut().at(path)?;
            for (c, w) in self.grid.iter().enumerate() {
                table.set_column_width(c, w.0).at(&format!("{path}/grid/{c}"))?;
            }
            table.set_row_height(0, self.row_heights[0].0).at(&format!("{path}/rowHeights/0"))?;
        }
        // The size edits move the frame to the grid total, but the heading
        // table's frame differs from its grid, so restore the plan frame.
        shape.set_rect(rect).at(&format!("{path}/rect"))?;
        let ncells = self.rows[0].cells.len();
        for (c, cell) in self.rows[0].cells.iter().enumerate() {
            let cp = format!("{path}/rows/0/cells/{c}");
            write_paragraphs(&mut shape.table_cell_mut(0, c).at(&cp)?, &cell.paragraphs, &cp)?;
            let mut table = shape.table_mut().at(&cp)?;
            for (side, value) in [(Side::Left, cell.margins[0].0), (Side::Top, cell.margins[1].0),
                (Side::Right, cell.margins[2].0), (Side::Bottom, cell.margins[3].0)] {
                table.set_margin(0, c, side, Some(value)).at(&format!("{cp}/margins"))?;
            }
            // Top, bottom and the outer vertical edges are unshared in a
            // one-row table, so they are written per cell. Each shared
            // vertical edge is written once below: set_border couples both
            // sides (ADR-0013 §3), so writing it from both cells would write
            // the same line twice.
            let mut edges = vec![("top", Edge::Top, &cell.borders.top),
                ("bottom", Edge::Bottom, &cell.borders.bottom)];
            if c == 0 {
                edges.push(("left", Edge::Left, &cell.borders.left));
            }
            if c + 1 == ncells {
                edges.push(("right", Edge::Right, &cell.borders.right));
            }
            for (name, edge, line) in edges {
                let bp = format!("{cp}/borders/{name}");
                let line = match line {
                    None => TableLine::None,
                    Some(l) => l.line(&bp)?,
                };
                table.set_border(0, c, edge, &line).at(&bp)?;
            }
        }
        // Validation refused differing shared edges, so both sides hold the
        // same line and one coupled write covers the edge (see the M1 unit 11
        // note for the missing independent-edge API).
        for c in 0..ncells.saturating_sub(1) {
            let bp = format!("{path}/rows/0/cells/{c}/borders/right");
            let line = match &self.rows[0].cells[c].borders.right {
                None => TableLine::None,
                Some(l) => l.line(&bp)?,
            };
            shape.table_mut().at(&bp)?.set_border(0, c, Edge::Right, &line).at(&bp)?;
        }
        Ok(())
    }
}

fn resolve<'a>(info: &'a DeckInfo, slide: &Slide, path: &str) -> Result<&'a LayoutRef> {
    let e = &slide.layout.existing;
    let mismatch = |field: &str| error("LayoutMismatch", &format!("{path}/layout/existing/{field}"), "layout reference differs from deck");
    let master = info.masters.get(e.master).ok_or_else(|| mismatch("master"))?;
    let layout = master.layouts.get(e.layout).ok_or_else(|| mismatch("layout"))?;
    if layout.name != e.name { return Err(mismatch("name")); }
    if layout.part != e.part { return Err(mismatch("part")); }
    // Different selectors can identify the same layout placeholder.
    let mut used = vec![false; layout.placeholders.len()];
    for (i, obj) in slide.objects.iter().enumerate() {
        let op = format!("{path}/objects/{i}");
        match obj.typed(&op)? {
            TypedObject::Shape(shape) => shape.validate(layout, &mut used, &op)?,
            TypedObject::Table(table) => table.validate(&op)?,
        }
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
    let layouts = plan.slides.iter().enumerate().map(|(i, s)| resolve(&info, s, &format!("/slides/{i}")))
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
    for (i, (slide, layout)) in plan.slides.iter().zip(layouts).enumerate() {
        let p = format!("/slides/{i}");
        let index = pres.slide_count();
        pres.add_slide(layout, None).at(&p)?.set_hidden(slide.hidden).at(&format!("{p}/hidden"))?;
        if let Some(notes) = &slide.notes {
            let n = format!("{p}/notes");
            pres.notes_mut_or_create(index).at(&n)?.body_mut().at(&n)?.set_text(notes).at(&n)?;
        }
        let mut out = pres.slide_mut(index).at(&p)?;
        for (j, obj) in slide.objects.iter().enumerate() {
            let op = format!("{p}/objects/{j}");
            match obj.typed(&op)? {
                TypedObject::Shape(shape) => shape.apply(&mut out, &op)?,
                TypedObject::Table(table) => table.apply(&mut out, &op)?,
            }
        }
    }
    pres.to_bytes().at("")
}
