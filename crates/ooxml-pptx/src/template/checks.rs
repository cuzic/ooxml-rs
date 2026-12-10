use std::collections::BTreeSet;

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{Detachable, ElementSpec, Lens, QName, RawNode, XmlDocument};
use ooxml_schema::{dml, pml};

use crate::names::{P_NS, P14_NS, REL_PRES_PROPS, REL_SLIDE, REL_SLIDE_LAYOUT};
use crate::replace::{self, Target};
use crate::write::{TextBodyMut, contains_field, node_at, para_shape};
use crate::{Error, LayoutRef, Presentation, Result};

use super::notes::{self, Definitions};
use super::parse::{self, LexError, Tag};
use super::{Body, Diagnostics, Kind, LocatedTag, Occurrence, ProblemCode, SlideBody, occurrence};

fn child(parent: &RawNode, name: QName) -> Option<(usize, &RawNode)> {
    parent.indexed_elements().find(|(_, node)| node.is(name))
}

fn related(presentation: &Presentation, part: &str, ty: &str) -> Result<Option<String>> {
    let rels = presentation.pkg.relationships(part)?;
    Ok(rels
        .by_type(ty)
        .filter_map(|edge| rels.resolve(edge))
        .find_map(|target| {
            crate::presentation::existing_part_name(&presentation.pkg, &target).map(str::to_owned)
        }))
}

pub(super) fn slide_layout(
    presentation: &Presentation,
    index: usize,
    layouts: &[LayoutRef],
) -> Result<Option<LayoutRef>> {
    let (_, part) = presentation.entry(index)?;
    let layout = related(presentation, &part, REL_SLIDE_LAYOUT)?;
    Ok(layouts
        .iter()
        .find(|entry| Some(&entry.part) == layout.as_ref())
        .cloned())
}

/// Shared preparation for the slide edit checks and T3. This only modifies
/// the private presentation that analysis (or render) opened.
pub(super) fn remove_slide_references(presentation: &mut Presentation) -> Result<()> {
    let main = presentation.main.clone();
    let root = presentation.pkg.xml_part(&main)?.root();
    if let Some((index, list)) = child(root, QName::new(P_NS, "extLst")) {
        let extensions: Vec<_> = list
            .indexed_elements()
            .filter(|(_, ext)| {
                ext.is(QName::new(P_NS, "ext"))
                    && child(ext, QName::new(P14_NS, "sectionLst")).is_some()
            })
            .map(|(i, _)| i)
            .collect();
        if !extensions.is_empty() {
            let remove_list = extensions.len() == list.elements().count();
            let doc = presentation.pkg.xml_part_mut(&main)?;
            if remove_list {
                doc.remove_element_at(&[index], |_, _| false);
            } else {
                for extension in extensions.into_iter().rev() {
                    doc.remove_element_at(&[index, extension], |_, _| false);
                }
            }
        }
    }
    if let Some(props) = related(presentation, &main, REL_PRES_PROPS)? {
        let root = presentation.pkg.xml_part(&props)?.root();
        if let Some((show_index, show)) = child(root, QName::new(P_NS, "showPr")) {
            let ranges: Vec<_> = show
                .indexed_elements()
                .filter(|(_, node)| node.is(QName::new(P_NS, "sldRg")))
                .map(|(index, _)| index)
                .collect();
            if !ranges.is_empty() {
                let doc = presentation.pkg.xml_part_mut(&props)?;
                for index in ranges.into_iter().rev() {
                    doc.remove_element_at(&[show_index, index], |_, _| false);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn analyze_slide(
    presentation: &mut Presentation,
    diag: &mut Diagnostics,
) -> (Vec<Body>, Definitions) {
    let mut bodies = Vec::new();
    let mut definitions = Definitions::default();

    if let Err(error) = read_slide(presentation, &mut bodies, diag) {
        diag.error(ProblemCode::SlideRead, None, error.to_string());
    }
    if let Err(error) = read_notes(presentation, &mut bodies, &mut definitions, diag) {
        diag.error(ProblemCode::SlideRead, None, error.to_string());
    }

    for (check, code) in [
        (
            Presentation::check_duplicate as fn(&mut Presentation, usize) -> Result<Option<Error>>,
            ProblemCode::SlideDuplicate,
        ),
        (Presentation::check_delete, ProblemCode::SlideDelete),
    ] {
        match check(presentation, diag.slide) {
            Ok(None) => {}
            Ok(Some(error)) | Err(error) => diag.error(code, None, error.to_string()),
        }
    }
    (bodies, definitions)
}

fn read_slide(
    presentation: &mut Presentation,
    bodies: &mut Vec<Body>,
    diag: &mut Diagnostics,
) -> Result<()> {
    let (_, part) = presentation.entry(diag.slide)?;
    let rels = presentation.pkg.relationships(&part);
    match rels {
        Ok(rels) => {
            for edge in rels.by_type(REL_SLIDE) {
                if let Some(target) = rels.resolve(edge)
                    && presentation.slides.iter().any(|s| {
                        s.part
                            .as_deref()
                            .is_some_and(|p| p.eq_ignore_ascii_case(&target))
                    })
                {
                    diag.error(
                        ProblemCode::SlideLink,
                        None,
                        format!("slide-jump relationship targets template slide {target:?}"),
                    );
                }
            }
        }
        Err(error) => diag.error(ProblemCode::SlideRead, None, error.to_string()),
    }

    let slide_ids: BTreeSet<_> = presentation.slides.iter().map(|s| s.slide_id).collect();
    let slide = presentation.slide(diag.slide)?;
    let doc = slide.document();
    check_zoom(doc.root(), &slide_ids, diag);
    let shapes = slide.shapes();
    let mut pending = Vec::new();
    for target in replace::targets(doc) {
        let shape = shapes.iter().find(|shape| shape.path() == target.shape);
        if shape.is_some_and(|shape| *shape.kind() == crate::ShapeKind::AlternateContent) {
            continue;
        }
        let at = occurrence(shape, false, target.cell);
        let mut body = scan_body(
            doc,
            &target.body,
            &at,
            &BTreeSet::new(),
            &mut Definitions::default(),
            diag,
        );
        if !body.tags.is_empty() {
            body.target = Some(SlideBody { shape: target.shape.clone(), cell: target.cell });
            pending.push((target, body, at));
        }
    }
    for shape in shapes
        .iter()
        .filter(|shape| *shape.kind() == crate::ShapeKind::AlternateContent)
    {
        check_alternate_content(shape.raw(), None, diag);
    }

    // Collect edit checks using the same body handles as the ordinary write API.
    if !pending.is_empty() {
        match presentation.slide_mut(diag.slide) {
            Ok(mut slide) => {
                for (Target { shape, cell, .. }, body, at) in pending {
                    let check = slide.shape_mut(&shape).and_then(|mut shape| match cell {
                        Some((row, col)) => shape
                            .table_cell_mut(row, col)
                            .map(|edit| check_editable(&edit, &body, &at, diag)),
                        None => shape
                            .text_body_mut()
                            .map(|edit| check_editable(&edit, &body, &at, diag)),
                    });
                    if let Err(error) = check {
                        report_locked(&body, diag, &error);
                    }
                    bodies.push(body);
                }
            }
            Err(error) => {
                for (_, body, _) in pending {
                    report_locked(&body, diag, &error);
                    bodies.push(body);
                }
            }
        }
    }
    Ok(())
}

fn read_notes(
    presentation: &mut Presentation,
    bodies: &mut Vec<Body>,
    definitions: &mut Definitions,
    diag: &mut Diagnostics,
) -> Result<()> {
    let Some(notes) = presentation.notes(diag.slide)? else {
        return Ok(());
    };
    let doc = notes.document();
    let location = match crate::notes::body_loc(doc) {
        Ok(location) => location,
        Err(Error::NoNotesBody) => return Ok(()),
        Err(error) => return Err(error),
    };
    let shape = notes.body_shape();
    let mut at = occurrence(shape.as_ref(), true, None);
    at.shape_id = location.shape_id;
    let mut names: BTreeSet<String> = bodies
        .iter()
        .flat_map(|body| &body.tags)
        .filter(|tag| !tag.name.is_empty())
        .map(|tag| tag.name.clone())
        .collect();
    let node = node_at(doc.root(), &location.body).expect("notes body");
    for paragraph in node
        .elements()
        .filter(|node| node.is(dml::Paragraph::QNAME))
    {
        for (_, tag) in parse::tags(&replace::paragraph_text(paragraph)) {
            if let Ok(
                Tag::Value(name) | Tag::Section(name) | Tag::Inverted(name) | Tag::End(Some(name)),
            ) = tag
            {
                names.insert(name.to_owned());
            }
        }
    }
    let body = scan_body(doc, &location.body, &at, &names, definitions, diag);
    if body.tags.is_empty() && body.directives.is_empty() {
        return Ok(());
    }
    match presentation.notes_mut(diag.slide).and_then(|mut notes| {
        notes
            .body_mut()
            .map(|edit| check_editable(&edit, &body, &at, diag))
    }) {
        Ok(()) => {}
        Err(error) => {
            report_locked(&body, diag, &error);
            for &paragraph in &body.directives {
                diag.error(
                    ProblemCode::LockedText,
                    Some(&Occurrence {
                        paragraph,
                        ..at.clone()
                    }),
                    error.to_string(),
                );
            }
        }
    }
    bodies.push(body);
    Ok(())
}

fn check_alternate_content(node: &RawNode, shape_id: Option<u32>, diag: &mut Diagnostics) {
    let shape_id = crate::read::raw_shape_id(node).or(shape_id);
    if node.is(pml::TextBody::QNAME) || node.is(dml::TextBody::QNAME) {
        for (paragraph, child) in node
            .elements()
            .filter(|c| c.is(dml::Paragraph::QNAME))
            .enumerate()
        {
            let text = replace::paragraph_text(child);
            if parse::tags(&text).next().is_some() {
                let problem = Occurrence {
                    shape_id: shape_id.unwrap_or_default(),
                    shape_name: None,
                    placeholder: None,
                    notes: false,
                    cell: None,
                    paragraph,
                };
                diag.error(
                    ProblemCode::LockedText,
                    Some(&problem),
                    Error::InsideAlternateContent.to_string(),
                );
            }
        }
        return;
    }
    for child in node.elements() {
        check_alternate_content(child, shape_id, diag);
    }
}

fn check_zoom(node: &RawNode, slide_ids: &BTreeSet<u32>, diag: &mut Diagnostics) {
    // [MS-PPTX] 2.2.15 and 2.10.3: zoom objects are in the Choice
    // branch, and a Slide Zoom stores its target on sldZmObj.
    let zoom = match (node.name().ns(), node.name().local()) {
        ("http://schemas.microsoft.com/office/powerpoint/2016/sectionzoom", "sectionZm") => {
            Some("Section Zoom")
        }
        ("http://schemas.microsoft.com/office/powerpoint/2016/summaryzoom", "summaryZm") => {
            Some("Summary Zoom")
        }
        ("http://schemas.microsoft.com/office/powerpoint/2016/slidezoom", "sldZmObj")
            if node
                .attr(QName::new("", "sldId"))
                .and_then(|id| id.trim().parse().ok())
                .is_some_and(|id| slide_ids.contains(&id)) =>
        {
            Some("Slide Zoom targets a template slide")
        }
        _ => None,
    };
    if let Some(message) = zoom {
        diag.error(ProblemCode::SlideZoom, None, message);
    }
    for child in node.elements() {
        check_zoom(child, slide_ids, diag);
    }
}

fn report_locked(body: &Body, diag: &mut Diagnostics, error: &Error) {
    for tag in &body.tags {
        diag.error(
            ProblemCode::LockedText,
            Some(&tag.occurrence),
            error.to_string(),
        );
    }
}

fn check_editable(edit: &TextBodyMut<'_>, body: &Body, at: &Occurrence, diag: &mut Diagnostics) {
    if let Err(error) = edit.guard().text() {
        report_locked(body, diag, &error);
    }
    // Inline sections also use the paragraph build/range lock (§2.1).
    if let Err(error @ Error::AnimatedParagraphs { .. }) = edit.guard().structure() {
        for tag in &body.tags {
            if matches!(tag.kind, Kind::Open { .. }) && tag.pair.is_some() {
                diag.error(
                    ProblemCode::SectionCopy,
                    Some(&tag.occurrence),
                    error.to_string(),
                );
            }
        }
    }
    for &paragraph in &body.directives {
        if let Err(error) = edit.guard().structure() {
            diag.error(
                ProblemCode::LockedText,
                Some(&Occurrence {
                    paragraph,
                    ..at.clone()
                }),
                error.to_string(),
            );
        }
    }

    let mut copy = BTreeSet::new();
    for tag in &body.tags {
        if matches!(tag.kind, Kind::Open { .. })
            && let Some(end) = tag.pair
        {
            copy.extend(tag.occurrence.paragraph + 1..body.tags[end].occurrence.paragraph);
        }
    }
    for paragraph in copy {
        match edit.check_duplicate_paragraph(paragraph) {
            Ok(None) => {}
            Ok(Some(error)) | Err(error) => {
                let at = Occurrence {
                    paragraph,
                    ..at.clone()
                };
                diag.error(ProblemCode::SectionCopy, Some(&at), copy_error(&error));
            }
        }
    }
}

fn copy_error(error: &Error) -> String {
    match error {
        Error::FormatNotCopyable(_) => {
            format!("{error}; links, unique attributes and extensions cannot be copied in sections")
        }
        _ => error.to_string(),
    }
}

fn scan_body(
    doc: &XmlDocument,
    path: &[usize],
    at: &Occurrence,
    names: &BTreeSet<String>,
    definitions: &mut Definitions,
    diag: &mut Diagnostics,
) -> Body {
    let node = node_at(doc.root(), path).expect("text body path");
    let children = replace::paragraphs(node);
    let mut body = Body::default();
    let mut open = Vec::new();
    let mut lengths = Vec::with_capacity(children.len());
    for (paragraph, &index) in children.iter().enumerate() {
        let at = Occurrence {
            paragraph,
            ..at.clone()
        };
        let node = node_at(node, &[index]).expect("paragraph path");
        let text = replace::paragraph_text(node);
        lengths.push(text.len());
        if at.notes && notes::read(&text, names, &at, definitions, diag) {
            body.directives.push(paragraph);
            check_paragraph(node, true, &at, diag);
            continue;
        }
        let mut tags = parse::tags(&text).peekable();
        if tags.peek().is_none() {
            continue;
        }
        check_paragraph(node, false, &at, diag);
        let para_path = [path, &[index]].concat();
        let items = replace::text_items(node);
        for (range, token) in tags {
            let single_line = match replace::template_tag_format(doc, &para_path, &items, &range) {
                Ok(single_line) => single_line,
                Err(error) => {
                    let code = match error {
                        Error::FieldInMatch => ProblemCode::FieldInTag,
                        Error::BreakInMatch => ProblemCode::BreakInTag,
                        _ => ProblemCode::UnsupportedParagraph,
                    };
                    diag.error(code, Some(&at), error.to_string());
                    false
                }
            };
            let (kind, name) = match token {
                Ok(Tag::Value(name)) => (Kind::Value, name),
                Ok(Tag::Current) => (Kind::Current, "."),
                Ok(Tag::Section(name)) => (Kind::Open { inverted: false }, name),
                Ok(Tag::Inverted(name)) => (Kind::Open { inverted: true }, name),
                Ok(Tag::End(name)) => (Kind::Close, name.unwrap_or_default()),
                Err(error) => {
                    lex_problem(error, &at, &text[range], diag);
                    continue;
                }
            };
            let parent = open.last().copied();
            let index = body.tags.len();
            let mut tag = LocatedTag {
                name: name.to_owned(),
                kind,
                occurrence: at.clone(),
                range,
                parent,
                pair: None,
                single_line,
            };
            if matches!(tag.kind, Kind::Open { .. }) {
                if matches!(tag.kind, Kind::Open { inverted: false })
                    && open.iter().any(|&i| {
                        let previous: &LocatedTag = &body.tags[i];
                        matches!(previous.kind, Kind::Open { inverted: false })
                            && previous.name == name
                    })
                {
                    diag.error(
                        ProblemCode::RecursiveSection,
                        Some(&at),
                        format!("positive section {name:?} encloses itself"),
                    );
                }
                open.push(index);
            } else if matches!(tag.kind, Kind::Close) {
                if let Some(start) = open.pop() {
                    if name.is_empty() || body.tags[start].name == name {
                        body.tags[start].pair = Some(index);
                        tag.pair = Some(start);
                        let start = &body.tags[start];
                        if start.occurrence.paragraph == tag.occurrence.paragraph {
                            if let Err(error) = check_inline_copy(
                                doc,
                                &para_path,
                                node,
                                &items,
                                start.range.end..tag.range.start,
                            ) {
                                diag.error(
                                    ProblemCode::SectionCopy,
                                    Some(&start.occurrence),
                                    copy_error(&error),
                                );
                            }
                        } else {
                            check_paragraph_section(
                                doc, path, &children, &lengths, start, &tag, diag,
                            );
                        }
                    } else {
                        diag.error(
                            ProblemCode::MismatchedSection,
                            Some(&at),
                            format!("{name:?} closes section {:?}", body.tags[start].name),
                        );
                    }
                } else {
                    diag.error(
                        ProblemCode::UnopenedSection,
                        Some(&at),
                        "closing tag has no opening tag in this text body",
                    );
                }
            }
            body.tags.push(tag);
        }
    }
    for index in open {
        let tag = &body.tags[index];
        diag.error(
            ProblemCode::UnclosedSection,
            Some(&tag.occurrence),
            format!(
                "section {:?} has no closing tag in this text body",
                tag.name
            ),
        );
    }
    body
}

fn lex_problem(error: LexError, at: &Occurrence, text: &str, diag: &mut Diagnostics) {
    let (code, message) = match error {
        LexError::UnclosedTag => (
            ProblemCode::UnclosedTag,
            "opening {{ has no closing delimiter".into(),
        ),
        LexError::UnopenedTag => (
            ProblemCode::UnopenedTag,
            "closing }} has no opening delimiter".into(),
        ),
        LexError::Whitespace { suggestion } => (
            ProblemCode::TagWhitespace,
            format!("remove whitespace from the tag: {suggestion}"),
        ),
        LexError::InvalidTag => (
            ProblemCode::InvalidTag,
            format!("unsupported template tag {text:?}"),
        ),
        LexError::ReservedName => (
            ProblemCode::ReservedName,
            format!("reserved template name in {text:?}"),
        ),
    };
    diag.error(code, Some(at), message);
}

fn check_paragraph(node: &RawNode, remove: bool, at: &Occurrence, diag: &mut Diagnostics) {
    if let Err(error) = para_shape(node) {
        diag.error(
            ProblemCode::UnsupportedParagraph,
            Some(at),
            error.to_string(),
        );
    }
    if remove && contains_field(node) {
        diag.error(
            ProblemCode::FieldInTag,
            Some(at),
            "a tag or directive paragraph to be removed contains a field",
        );
    }
}

fn check_paragraph_section(
    doc: &XmlDocument,
    body: &[usize],
    children: &[usize],
    lengths: &[usize],
    start: &LocatedTag,
    end: &LocatedTag,
    diag: &mut Diagnostics,
) {
    let a = start.occurrence.paragraph;
    let b = end.occurrence.paragraph;
    let path = |index: usize| [body, &[children[index]]].concat();
    if start.range == (0..lengths[a]) && end.range == (0..lengths[b]) {
        for (index, tag) in [(a, start), (b, end)] {
            let paragraph = node_at(doc.root(), &path(index)).expect("paragraph");
            if contains_field(paragraph) {
                diag.error(
                    ProblemCode::FieldInTag,
                    Some(&tag.occurrence),
                    "a section delimiter paragraph contains a field",
                );
            }
        }
    } else {
        diag.error(
            ProblemCode::SectionPlacement,
            Some(&start.occurrence),
            "both cross-paragraph section delimiters must occupy their entire paragraph",
        );
    }
}

macro_rules! copyable_item {
    ($name:ident, $original:ty) => {
        enum $name {}
        impl ooxml_core::schema::__private::Sealed for $name {}
        impl ElementSpec for $name {
            const QNAME: QName = <$original>::QNAME;
            const SDK_NAME: &'static str = <$original>::SDK_NAME;
            const ATTRS: &'static [ooxml_core::AttrSpec] = <$original>::ATTRS;
            const CONTENT: ooxml_core::Content = <$original>::CONTENT;
        }
        impl Detachable for $name {
            const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] =
                dml::RunProperties::UNIQUE_ATTRS;
        }
    };
}

copyable_item!(CopyRun, dml::Run);
copyable_item!(CopyBreak, dml::Break);

fn check_inline_copy(
    doc: &XmlDocument,
    paragraph: &[usize],
    node: &RawNode,
    items: &[replace::TextItem<'_>],
    range: std::ops::Range<usize>,
) -> Result<()> {
    // Include zero-width XML items physically between the tags too. An
    // empty cached field still has an ID and cannot be duplicated.
    let (after_open, _) = super::inline::after(items, range.start);
    let (before_close, _) = super::inline::before(items, range.end);
    let open = &items[after_open];
    let close = &items[before_close];
    if open.child == close.child && range.is_empty() {
        return Ok(());
    }
    let first = open.child + usize::from(open.range.end == range.start);
    let stop = close.child + usize::from(close.range.start < range.end);
    for (index, child) in node
        .indexed_elements()
        .skip_while(|(index, _)| *index < first)
        .take_while(|(index, _)| *index < stop)
    {
        if child.is(dml::Field::QNAME) {
            return Err(Error::FieldInMatch);
        }
        if child.is(MC_ALTERNATE_CONTENT) {
            return Err(Error::FormatNotCopyable("a:p"));
        }
        let path = [paragraph, &[index]].concat();
        if child.is(dml::Run::QNAME) {
            check_copy::<CopyRun>(doc, &path, paragraph)?;
        } else if child.is(dml::Break::QNAME) {
            check_copy::<CopyBreak>(doc, &path, paragraph)?;
        }
    }
    Ok(())
}

fn check_copy<T: Detachable>(doc: &XmlDocument, path: &[usize], paragraph: &[usize]) -> Result<()> {
    Lens::<T>::at(doc.root(), path)?
        .detach_as::<T>(&[])
        .map_err(|error| match error {
            ooxml_core::Error::NotDetachable { .. } => Error::FormatNotCopyable("inline run"),
            error => error.into(),
        })?
        .check_insert_under(doc, paragraph, 0)?;
    Ok(())
}
