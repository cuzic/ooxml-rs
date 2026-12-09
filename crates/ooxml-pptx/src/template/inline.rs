//! Expand inline sections from the analyzed run boundaries. Value tags travel
//! with the copied text and are filled afterwards at their new byte ranges.

use std::ops::Range;

use ooxml_core::{RawNode, XmlDocument};
use ooxml_schema::dml;

use crate::replace::{TextItem, item_text, text_items};
use crate::write::{node_at, paragraph_lens};
use crate::{Error, Result};

use super::render::{Scope, Sections};
use super::{Kind, LocatedTag};

type Point = (usize, usize); // text item number and byte offset within it

// Use the same two-sided boundaries as the inline copy check. Empty
// elements between the tags belong to the section even at equal offsets.
pub(super) fn after(items: &[TextItem<'_>], byte: usize) -> Point {
    let index = items.partition_point(|item| item.range.start < byte) - 1;
    (index, byte - items[index].range.start)
}

pub(super) fn before(items: &[TextItem<'_>], byte: usize) -> Point {
    let index = items.partition_point(|item| item.range.end <= byte);
    (index, byte - items[index].range.start)
}

struct Fragment {
    item: usize,
    first: Range<usize>,
    following: Vec<Range<usize>>,
}

struct Expansion<'a> {
    tags: &'a [LocatedTag],
    items: &'a [TextItem<'a>],
    fragments: Vec<Fragment>,
    values: Vec<(Range<usize>, String)>,
    bytes: usize,
}

impl Expansion<'_> {
    fn slice(&mut self, start: Point, end: Point) {
        for (index, item) in self
            .items
            .iter()
            .enumerate()
            .skip(start.0)
            .take(end.0.saturating_add(1) - start.0)
        {
            let len = item.range.len();
            let first = if index == start.0 { start.1 } else { 0 };
            let last = if index == end.0 { end.1 } else { len };
            if first == last && (len > 0 || index == end.0) {
                continue;
            }
            if let Some(previous) = self.fragments.last_mut()
                && len > 0
                && previous.item == index
                && previous.following.last().unwrap_or(&previous.first).end <= first
            {
                // A delimiter can cut a run without copying it, including a
                // linked run around an empty section. Keep its pieces together
                // whenever we continue forward through that same source run.
                previous.following.push(first..last);
            } else {
                self.fragments.push(Fragment {
                    item: index,
                    first: first..last,
                    following: Vec::new(),
                });
            }
            self.bytes += last - first;
        }
    }

    fn emit(&mut self, tags: Range<usize>, scope: &Scope<'_>) {
        let mut scope = scope.clone();
        let mut sections = Sections::default();
        let mut index = tags.start;
        let mut cursor = (0, 0);
        let mut source_byte = 0;
        let mut dest_byte = 0;
        while index < tags.end {
            let tag = &self.tags[index];
            match tag.kind {
                Kind::Value | Kind::Current => {
                    let start = dest_byte + (tag.range.start - source_byte);
                    self.values
                        .push((start..start + tag.range.len(), scope.text(tag).to_owned()));
                    index += 1;
                }
                Kind::Open { .. } | Kind::Close => {
                    self.slice(cursor, before(self.items, tag.range.start));
                    index = if matches!(tag.kind, Kind::Open { .. }) {
                        let close = tag.pair.expect("paired section");
                        sections.open(index + 1..close, tag, &mut scope)
                    } else {
                        sections.advance(&mut scope)
                    };
                    // The delimiter before the next token is the opening tag
                    // of an active iteration or the closing tag we just skipped.
                    source_byte = self.tags[index - 1].range.end;
                    cursor = after(self.items, source_byte);
                    dest_byte = self.bytes;
                }
            }
        }
        self.slice(cursor, (self.items.len(), 0));
    }
}

fn unchanged(fragment: &Fragment, item: usize, items: &[TextItem<'_>]) -> bool {
    fragment.item == item
        && fragment.following.is_empty()
        && fragment.first == (0..items[item].range.len())
}

pub(super) fn expand(
    doc: &mut XmlDocument,
    path: &[usize],
    tags: &[LocatedTag],
    range: Range<usize>,
    scope: &Scope<'_>,
) -> Result<Vec<(Range<usize>, String)>> {
    let paragraph = node_at(doc.root(), path).expect("paragraph path");
    let items = text_items(paragraph);
    let mut expansion = Expansion {
        tags,
        items: &items,
        fragments: Vec::new(),
        values: Vec::new(),
        bytes: 0,
    };
    expansion.emit(range, scope);
    let Expansion {
        fragments, values, ..
    } = expansion;

    // Keep the original elements outside the changed interval. Copied
    // fragments stay under the same parent and keep their namespace context.
    let prefix = fragments
        .iter()
        .enumerate()
        .take_while(|(index, fragment)| unchanged(fragment, *index, &items))
        .count();
    let suffix = fragments[prefix..]
        .iter()
        .rev()
        .zip((prefix..items.len()).rev())
        .take_while(|(fragment, index)| unchanged(fragment, *index, &items))
        .count();
    let removed: Vec<_> = items[prefix..items.len() - suffix]
        .iter()
        .map(|item| item.child)
        .collect();
    let inserted: Vec<(RawNode, Option<String>)> = fragments[prefix..fragments.len() - suffix]
        .iter()
        .map(|fragment| {
            let item = &items[fragment.item];
            let cropped = (!unchanged(fragment, fragment.item, &items)).then(|| {
                let source = item_text(item.node);
                std::iter::once(&fragment.first)
                    .chain(&fragment.following)
                    .map(|range| &source[range.clone()])
                    .collect::<String>()
            });
            (item.node.clone(), cropped)
        })
        .collect();
    if let Some(&first) = removed.first() {
        for &child in removed.iter().rev() {
            assert!(
                doc.remove_element_at(&[path, &[child]].concat(), |_, _| false)
                    .is_some()
            );
        }
        let (&paragraph, body) = path.split_last().expect("paragraph path");
        for (child, (node, cropped)) in (first..).zip(inserted) {
            assert!(doc.insert_element_at(path, child, node));
            if let Some(text) = cropped {
                let p = paragraph_lens(doc, body, paragraph)?;
                let mut run = p
                    .into_child_at::<dml::Run>(child)
                    .ok_or(Error::RunNotFound(child))?;
                run.get_or_insert::<dml::Text>()?.set_text(&text)?;
            }
        }
    }
    Ok(values)
}
