use std::ops::Range;

use ooxml_core::QName;
use ooxml_schema::pml;
use sha2::{Digest, Sha256};

use crate::replace::{self, MixedFormat};
use crate::write::{TextBodyMut, node_at, paragraph_lens};
use crate::{Error, Presentation, Result};

use super::{Body, Data, Kind, LocatedTag, Template, Value, checks};

impl Template {
    /// Builds a new deck using the exact bytes passed to [Self::analyze].
    /// Returns validation errors together, before checking the byte fingerprint.
    pub fn render(&self, pptx: &[u8], data: &Data) -> Result<Vec<u8>> {
        self.render_impl(
            pptx,
            data,
            #[cfg(test)]
            |_| Ok(()),
        )
    }

    fn render_impl(
        &self,
        pptx: &[u8],
        data: &Data,
        #[cfg(test)] after_duplicate: impl Fn(usize) -> Result<()>,
    ) -> Result<Vec<u8>> {
        let errors = self.validate(data);
        if !errors.is_empty() {
            return Err(Error::InvalidData(errors));
        }
        if self.fingerprint != Some(Sha256::digest(pptx).into()) {
            return Err(Error::TemplateMismatch);
        }

        let mut presentation = Presentation::from_bytes(pptx.to_vec())?;
        checks::remove_slide_references(&mut presentation)?;
        let originals = presentation.slide_count();
        for entry in &data.slides {
            let layout = self
                .layouts
                .iter()
                .find(|l| l.name == entry.layout)
                .expect("validated layout");
            let index = presentation.slide_count();
            let scope = Scope {
                values: &entry.values,
                items: Vec::new(),
            };
            let bodies = &self.bodies[layout.slide_index];
            {
                let mut copy = presentation.duplicate_slide(layout.slide_index, Some(index))?;
                #[cfg(test)]
                after_duplicate(index - originals + 1)?;
                copy.doc
                    .lens_mut::<pml::Slide>()?
                    .remove_attr(QName::new("", "show"))?;
                for body in bodies {
                    if let Some(target) = &body.target {
                        let mut shape = copy.shape_mut(&target.shape)?;
                        let mut text = match target.cell {
                            Some((row, col)) => shape.table_cell_mut(row, col)?,
                            None => shape.text_body_mut()?,
                        };
                        render_body(&mut text, body, &scope)?;
                    }
                }
            }
            if let Some(body) = bodies.iter().find(|body| body.target.is_none()) {
                let mut notes = presentation.notes_mut(index)?;
                render_body(&mut notes.body_mut()?, body, &scope)?;
            }
        }
        for index in (0..originals).rev() {
            presentation.delete_slide(index)?;
        }
        presentation.clear_hidden_slide_count()?;
        presentation.to_bytes()
    }
}

#[derive(Clone)]
pub(super) struct Scope<'a> {
    values: &'a [(String, Value)],
    items: Vec<&'a Value>,
}

impl<'a> Scope<'a> {
    fn lookup(&self, name: &str) -> &'a Value {
        // Analysis rejects names that would shadow a field across item scopes.
        self.items
            .iter()
            .rev()
            .filter_map(|item| match item {
                Value::Object(fields) => Some(fields.as_slice()),
                _ => None,
            })
            .chain(std::iter::once(self.values))
            .flatten()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
            .expect("validated field")
    }

    pub(super) fn text(&self, tag: &LocatedTag) -> &'a str {
        let value = if matches!(tag.kind, Kind::Current) {
            self.items.last().expect("validated text-list item")
        } else {
            self.lookup(&tag.name)
        };
        let Value::Text(text) = value else {
            unreachable!("validated text field");
        };
        text
    }
}

enum Iterations<'a> {
    Once(bool),
    Items(std::slice::Iter<'a, Value>),
}

impl<'a> Iterations<'a> {
    fn next(&mut self) -> Option<Option<&'a Value>> {
        match self {
            Self::Once(pending) => std::mem::take(pending).then_some(None),
            Self::Items(items) => items.next().map(Some),
        }
    }
}

struct Loop<'a> {
    contents: Range<usize>,
    pending: Iterations<'a>,
    entered_item: bool,
}

/// Walk section delimiters without recursive calls. The indices are tag
/// numbers for inline sections and paragraph numbers for block sections.
#[derive(Default)]
pub(super) struct Sections<'a> {
    active: Vec<Loop<'a>>,
}

impl<'a> Sections<'a> {
    pub(super) fn open(
        &mut self,
        contents: Range<usize>,
        tag: &LocatedTag,
        scope: &mut Scope<'a>,
    ) -> usize {
        let Kind::Open { inverted } = tag.kind else {
            unreachable!("section opening tag");
        };
        let pending = match scope.lookup(&tag.name) {
            Value::Bool(value) => Iterations::Once(*value != inverted),
            Value::List(list) if inverted => Iterations::Once(list.is_empty()),
            Value::List(list) => Iterations::Items(list.iter()),
            _ => unreachable!("validated section type"),
        };
        self.active.push(Loop {
            contents,
            pending,
            entered_item: false,
        });
        self.advance(scope)
    }

    pub(super) fn ends_at(&self, index: usize) -> bool {
        self.active
            .last()
            .is_some_and(|section| section.contents.end == index)
    }

    pub(super) fn advance(&mut self, scope: &mut Scope<'a>) -> usize {
        let section = self.active.last_mut().expect("open section");
        if section.entered_item {
            scope.items.pop();
        }
        if let Some(item) = section.pending.next() {
            section.entered_item = item.is_some();
            scope.items.extend(item);
            section.contents.start
        } else {
            let next = section.contents.end + 1;
            self.active.pop();
            next
        }
    }
}

struct Paragraphs<'a> {
    body: &'a Body,
    // Entries map original paragraph numbers to their tags. Directive paragraphs
    // remain in this index even after removal from the notes.
    tags: Vec<Range<usize>>,
}

impl<'a> Paragraphs<'a> {
    fn new(body: &'a Body, count: usize) -> Self {
        let mut next = 0;
        let tags = (0..count)
            .map(|paragraph| {
                let start = next;
                next +=
                    body.tags[next..].partition_point(|tag| tag.occurrence.paragraph <= paragraph);
                start..next
            })
            .collect();
        Self { body, tags }
    }

    fn section_end(&self, paragraph: usize) -> Option<usize> {
        let first = self.tags[paragraph].clone().next()?;
        let tag = &self.body.tags[first];
        if !matches!(tag.kind, Kind::Open { .. }) {
            return None;
        }
        let close = self.body.tags[tag.pair.expect("paired section")]
            .occurrence
            .paragraph;
        (close > paragraph).then_some(close)
    }

    fn emit(
        &self,
        range: Range<usize>,
        scope: &Scope<'_>,
        mut emit: impl FnMut(usize, &Scope<'_>) -> Result<()>,
    ) -> Result<()> {
        let mut scope = scope.clone();
        let mut sections = Sections::default();
        let mut paragraph = range.start;
        while paragraph < range.end {
            if sections.ends_at(paragraph) {
                paragraph = sections.advance(&mut scope);
            } else if let Some(end) = self.section_end(paragraph) {
                let tag = &self.body.tags[self.tags[paragraph].start];
                paragraph = sections.open(paragraph + 1..end, tag, &mut scope);
            } else {
                if self.body.directives.binary_search(&paragraph).is_err() {
                    emit(paragraph, &scope)?;
                }
                paragraph += 1;
            }
        }
        Ok(())
    }

    fn fill(
        &self,
        edit: &mut TextBodyMut<'_>,
        at: usize,
        original: usize,
        scope: &Scope<'_>,
    ) -> Result<()> {
        let tags = self.tags[original].clone();
        if tags.is_empty() {
            return Ok(());
        }
        let child = edit.para_child(at)?;
        let path = [edit.path.as_slice(), &[child]].concat();
        let values = if self.body.tags[tags.clone()]
            .iter()
            .any(|tag| matches!(tag.kind, Kind::Open { .. }))
        {
            super::inline::expand(&mut edit.doc, &path, &self.body.tags, tags, scope)?
        } else {
            self.body.tags[tags]
                .iter()
                .map(|tag| (tag.range.clone(), scope.text(tag).to_owned()))
                .collect()
        };
        let normalized: Vec<_> = values
            .iter()
            .map(|(range, text)| {
                (
                    range.clone(),
                    text.replace("\r\n", "\n").replace('\r', "\n"),
                )
            })
            .collect();
        let replacements: Vec<_> = normalized
            .iter()
            .map(|(range, text)| (range.clone(), text.split('\n').collect::<Vec<_>>()))
            .collect();
        let mut plan = replace::plan_ranges(
            &edit.doc,
            &path,
            replacements
                .iter()
                .map(|(range, parts)| (range.clone(), parts.as_slice())),
            MixedFormat::Allow,
            true,
        );
        if let Some((_, error)) = plan.refused.pop() {
            return Err(error);
        }
        replace::apply_plan(&mut edit.doc, &edit.path, child, &plan)
    }
}

fn clear_paragraph(edit: &mut TextBodyMut<'_>, paragraph: usize) -> Result<()> {
    let child = edit.para_child(paragraph)?;
    let path = [edit.path.as_slice(), &[child]].concat();
    let node = node_at(edit.doc.root(), &path).expect("paragraph path");
    let slots: Vec<_> = replace::text_items(node)
        .into_iter()
        .map(|item| item.child)
        .collect();
    let mut paragraph = paragraph_lens(&mut edit.doc, &edit.path, child)?;
    for child in slots.into_iter().rev() {
        paragraph.remove_at(child);
    }
    Ok(())
}

fn render_body(edit: &mut TextBodyMut<'_>, body: &Body, scope: &Scope<'_>) -> Result<()> {
    let count = edit.paragraph_count();
    let paragraphs = Paragraphs::new(body, count);
    // Remove directives first, then translate source paragraph numbers to the
    // surviving originals. The output of each block is inserted to its right.
    for &directive in body.directives.iter().rev() {
        if edit.paragraph_count() == 1 {
            return clear_paragraph(edit, 0);
        }
        edit.remove_paragraph(directive)?;
    }
    let position = |index| index - body.directives.partition_point(|&removed| removed < index);

    let mut blocks = Vec::new();
    let mut first = 0;
    while first < count {
        let end = paragraphs.section_end(first);
        blocks.push((first, end));
        first = end.unwrap_or(first) + 1;
    }
    for (first, end) in blocks.into_iter().rev() {
        let at = position(first);
        if let Some(end) = end {
            let stop = position(end) + 1;
            let mut insert = stop;
            paragraphs.emit(first..end + 1, scope, |original, item| {
                edit.duplicate_paragraph(position(original), insert)?;
                paragraphs.fill(edit, insert, original, item)?;
                insert += 1;
                Ok(())
            })?;
            for remove in (at..stop).rev() {
                if edit.paragraph_count() == 1 {
                    clear_paragraph(edit, 0)?;
                } else {
                    edit.remove_paragraph(remove)?;
                }
            }
        } else if body.directives.binary_search(&first).is_err() {
            paragraphs.fill(edit, at, first, scope)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::SlideData;

    #[test]
    fn render_failure_after_second_duplicate_preserves_input() {
        let mut deck = Presentation::new().unwrap();
        let layout = deck.layouts().unwrap().remove(0);
        deck.add_slide(&layout, None).unwrap();
        let input = deck.to_bytes().unwrap();
        let before = input.clone();
        let template = Template::analyze(&input).unwrap();
        let data = Data {
            slides: vec![
                SlideData {
                    layout: "slide1".into(),
                    values: Vec::new()
                };
                3
            ],
        };
        let visited = std::cell::Cell::new(0);
        let result = template.render_impl(&input, &data, |number| {
            visited.set(number);
            if number == 2 {
                Err(Error::UnsupportedContent(
                    "injected after second duplicate".into(),
                ))
            } else {
                Ok(())
            }
        });
        std::assert_matches!(result, Err(Error::UnsupportedContent(reason)) if reason == "injected after second duplicate");
        assert_eq!(visited.get(), 2);
        assert_eq!(input, before);
        assert!(template.render(&input, &data).is_ok());
    }
}
