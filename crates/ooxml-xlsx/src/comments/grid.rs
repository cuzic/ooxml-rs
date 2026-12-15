//! Staged movement of direct notes and comment threads (ADR-0018 §3.6.2–3.6.3).

use std::collections::{BTreeMap, HashMap, HashSet};

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{Package, QName, RawNode, XmlDocument};

use super::{REL_NOTES, notes, threads, vml, xml};
use crate::formula::structural::Axis;
use crate::sheet_ops::RewrittenLocation;
use crate::{CellIndex, Error, Result};

const VML: &str = "urn:schemas-microsoft-com:vml";
const EXCEL: &str = "urn:schemas-microsoft-com:office:excel";

pub(crate) struct NoteGridPatch {
    pub(crate) part: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) handled: HashSet<usize>,
    pub(crate) rewritten: Vec<RewrittenLocation>,
}

struct PartEdits<'a> {
    part: &'a str,
    doc: &'a XmlDocument,
    patches: Vec<xml::Patch>,
    handled: HashSet<usize>,
    rewritten: Vec<RewrittenLocation>,
}

impl<'a> PartEdits<'a> {
    fn new(part: &'a str, doc: &'a XmlDocument) -> Self {
        Self {
            part,
            doc,
            patches: Vec::new(),
            handled: HashSet::new(),
            rewritten: Vec::new(),
        }
    }

    fn replace(
        &mut self,
        node: &RawNode,
        location: &str,
        before: &str,
        after: String,
    ) -> Result<()> {
        let span = self
            .doc
            .source()
            .substr_range(before)
            .ok_or_else(|| blocked(self.part, location))?;
        self.handled.insert(node.span().expect("parsed node").start);
        self.patches.push((span.into(), after.clone()));
        self.rewritten.push(RewrittenLocation {
            part: self.part.to_owned(),
            location: location.to_owned(),
            before: before.to_owned(),
            after,
        });
        Ok(())
    }

    fn finish(self) -> Option<NoteGridPatch> {
        if self.patches.is_empty() {
            return None;
        }
        Some(NoteGridPatch {
            part: self.part.to_owned(),
            bytes: xml::render(self.doc, self.patches).into_bytes(),
            handled: self.handled,
            rewritten: self.rewritten,
        })
    }
}

fn blocked(part: &str, place: &str) -> Error {
    Error::StructureBlocked {
        part: part.into(),
        place: place.into(),
    }
}

fn unique_child(node: &RawNode, name: QName) -> Option<&RawNode> {
    let mut matches = node.elements().filter(|child| child.is(name));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn text_span<'a>(doc: &'a XmlDocument, node: &RawNode) -> Option<&'a str> {
    let span = node.span()?;
    let (close, _) = span.close?;
    let text = &doc.source()[span.open_end..close];
    (!text.contains(['<', '&'])).then_some(text)
}

struct ThreadIndex {
    part: Option<(String, XmlDocument)>,
    cells: HashSet<CellIndex>,
    ids: HashSet<String>,
}

impl ThreadIndex {
    fn read(pkg: &Package, sheet: &str) -> Result<Self> {
        let part = threads::read(pkg, sheet)?;
        let mut cells = HashSet::new();
        let mut ids = HashSet::new();
        if let Some((_, doc)) = &part {
            for entry in crate::images::walk(doc.root()).filter(|entry| entry.is(threads::ENTRY)) {
                if let Some(reference) = entry.attr(xml::attr("ref")) {
                    cells.insert(CellIndex::parse(reference)?);
                }
                ids.extend(entry.attr(xml::attr("id")).map(str::to_ascii_uppercase));
            }
        }
        Ok(Self { part, cells, ids })
    }

    fn matches(&self, at: CellIndex, comments: &[&RawNode]) -> bool {
        self.cells.contains(&at)
            || comments.iter().any(|note| {
                note.attr(notes::UID)
                    .is_some_and(|uid| self.ids.contains(&uid.to_ascii_uppercase()))
            })
    }
}

struct ThreadMove<'a> {
    from: CellIndex,
    to: CellIndex,
    fallback: &'a RawNode,
}

fn plan_thread_moves(
    pkg: &Package,
    sheet: &str,
    index: Option<ThreadIndex>,
    moves: &[ThreadMove<'_>],
    notes: &notes::Notes<'_>,
    notes_part: &str,
) -> Result<Option<NoteGridPatch>> {
    if moves.is_empty() {
        return Ok(None);
    }
    let (part, doc) = index
        .and_then(|index| index.part)
        .ok_or_else(|| blocked(notes_part, "threaded comment fallback has no thread"))?;
    xml::require_owner(pkg, &part, sheet)?;

    // A nested thread entry or a compatibility branch can hide another
    // representation of the thread being moved.
    for direct in doc.root().elements() {
        if direct.is(MC_ALTERNATE_CONTENT)
            || direct
                .elements()
                .flat_map(crate::images::walk)
                .any(|node| node.is(MC_ALTERNATE_CONTENT) || node.is(threads::ENTRY))
        {
            return Err(blocked(&part, "wrapped threaded comment"));
        }
    }

    let mut by_id = HashMap::new();
    let mut by_cell = BTreeMap::<_, Vec<_>>::new();
    let reference = xml::attr("ref");
    let parent_id = xml::attr("parentId");
    for node in threads::direct_entries(&part, &doc)? {
        let id = node
            .attr(xml::attr("id"))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| blocked(&part, "threaded comment id"))?;
        if by_id.insert(id.to_ascii_uppercase(), node).is_some() {
            return Err(blocked(&part, "duplicate threaded comment id"));
        }
        let cell = node
            .attr(reference)
            .and_then(|value| CellIndex::parse(value).ok())
            .ok_or_else(|| blocked(&part, "threaded comment reference"))?;
        by_cell.entry(cell).or_default().push(node);
    }
    for reply in by_id.values() {
        if let Some(parent) = reply.attr(parent_id) {
            let valid = by_id.get(&parent.to_ascii_uppercase()).is_some_and(|root| {
                root.attr(parent_id).is_none() && root.attr(reference) == reply.attr(reference)
            });
            if !valid {
                return Err(blocked(&part, "threaded comment parent"));
            }
        }
    }

    let mut edits = PartEdits::new(&part, &doc);
    for movement in moves {
        let entries = by_cell
            .get(&movement.from)
            .ok_or_else(|| blocked(notes_part, "threaded comment fallback has no matching cell"))?;
        let root_id = threads::root_id(&part, entries)?;
        let author = format!("tc={root_id}");
        if movement.fallback.attr(notes::UID) != Some(root_id)
            || !notes
                .author_element(movement.fallback)
                .is_some_and(|node| node.text() == author)
        {
            return Err(blocked(notes_part, "threaded comment fallback identity"));
        }
        for entry in entries {
            let before = entry.attr(reference).expect("validated thread reference");
            edits.replace(
                entry,
                "threadedComment@ref",
                before,
                movement.to.to_string(),
            )?;
        }
    }
    Ok(edits.finish())
}

pub(crate) fn plan_note_grid(
    pkg: &mut Package,
    sheet: &str,
    axis: Axis,
    inserting: bool,
    shift: impl Fn(u32, &str) -> Result<Option<u32>>,
) -> Result<Vec<NoteGridPatch>> {
    // The generic object guards still run when the relationship/path cannot be
    // identified as a standard direct notes pair.
    let Ok(Some(notes_part)) = xml::target(pkg, sheet, REL_NOTES) else {
        return Ok(Vec::new());
    };
    let Ok(notes_doc) = xml::read(pkg, &notes_part, notes::ROOT) else {
        return Ok(Vec::new());
    };
    let Ok(notes) = notes::Notes::new(&notes_doc, &notes_part) else {
        return Ok(Vec::new());
    };
    let Ok(Some((vml_part, vml_doc))) = vml::read(pkg, sheet) else {
        return Ok(Vec::new());
    };

    let note_list = xml::child(notes_doc.root(), QName::new(crate::SML_NS, "commentList"))
        .expect("validated comment list");
    let mut entries = BTreeMap::<_, Vec<_>>::new();
    for (at, node) in notes.positions().zip(note_list.elements()) {
        entries.entry(at).or_default().push(node);
    }
    let direct: HashSet<_> = vml_doc
        .root()
        .elements()
        .filter_map(|node| node.span().map(|span| span.start))
        .collect();
    let mut shapes = HashMap::<_, Vec<_>>::new();
    for shape in
        crate::images::walk(vml_doc.root()).filter(|node| node.is(QName::new(VML, "shape")))
    {
        let is_direct = shape
            .span()
            .is_some_and(|span| direct.contains(&span.start));
        let Some(client) = unique_child(shape, QName::new(EXCEL, "ClientData")) else {
            continue;
        };
        if client.attr(xml::attr("ObjectType")) != Some("Note") {
            continue;
        }
        let (Some(row), Some(col)) = (
            unique_child(client, QName::new(EXCEL, "Row")),
            unique_child(client, QName::new(EXCEL, "Column")),
        ) else {
            continue;
        };
        let at = text_span(&vml_doc, row)
            .and_then(|row| row.trim().parse().ok())
            .zip(text_span(&vml_doc, col).and_then(|col| col.trim().parse().ok()))
            .and_then(|(row, col)| CellIndex::new(row, col).ok());
        let Some(at) = at else { continue };
        shapes.entry(at).or_default().push((
            is_direct,
            client,
            match axis {
                Axis::Row => row,
                Axis::Column => col,
            },
        ));
    }

    let mut comment_edits = PartEdits::new(&notes_part, &notes_doc);
    let mut shape_edits = PartEdits::new(&vml_part, &vml_doc);
    let (coordinate, anchor_index) = match axis {
        Axis::Row => ("Row", 2),
        Axis::Column => ("Column", 0),
    };
    let mut thread_index = None;
    let mut thread_moves = Vec::new();
    for (at, comments) in entries {
        let coordinate_index = match axis {
            Axis::Row => at.row,
            Axis::Column => at.col,
        };
        let Some(shifted) = shift(coordinate_index, &at.to_string())? else {
            return Err(blocked(&notes_part, "comment deletion"));
        };
        let moved = shifted != coordinate_index;
        let Some([(true, client, field)]) = shapes.get(&at).map(Vec::as_slice) else {
            if moved {
                return Err(blocked(&vml_part, "missing or ambiguous VML note shape"));
            }
            continue;
        };
        let Some(anchor) = unique_child(client, QName::new(EXCEL, "Anchor")) else {
            if moved {
                return Err(blocked(&vml_part, "missing or ambiguous VML note anchor"));
            }
            continue;
        };
        let text = anchor.text();
        let fields: Vec<_> = text.split(',').collect();
        let [_, _, _, _, _, _, _, _] = fields.as_slice() else {
            return Err(blocked(&vml_part, "note anchor"));
        };
        let mut corners = Vec::new();
        for position in [anchor_index, anchor_index + 4] {
            let old = fields[position]
                .trim()
                .parse::<u32>()
                .map_err(|_| blocked(&vml_part, "note anchor"))?;
            let next = shift(old, "note anchor")?
                .ok_or_else(|| blocked(&vml_part, "note anchor deletion"))?;
            if old != next {
                corners.push((position, next));
            }
        }
        if !moved && corners.is_empty() {
            continue;
        }
        let source =
            text_span(&vml_doc, anchor).ok_or_else(|| blocked(&vml_part, "note anchor"))?;
        let raw_fields: Vec<_> = source.split(',').collect();
        if raw_fields.len() != fields.len()
            || raw_fields
                .iter()
                .any(|field| field.trim().parse::<i32>().is_err())
        {
            return Err(blocked(&vml_part, "note anchor"));
        }
        if thread_index.is_none() {
            thread_index = Some(ThreadIndex::read(pkg, sheet)?);
        }
        let mut target = at;
        match axis {
            Axis::Row => target.row = shifted,
            Axis::Column => target.col = shifted,
        }
        let threads = thread_index.as_ref().expect("thread index loaded");
        // For insertion, a fallback marker alone is enough to require its thread.
        // Deletion retains the legacy matching rule based on the existing thread part.
        let marked_fallback = inserting
            && comments.iter().any(|note| {
                notes
                    .author_element(note)
                    .is_some_and(|author| author.text().starts_with("tc={"))
            });
        if threads.matches(at, &comments) || marked_fallback {
            let [fallback] = comments.as_slice() else {
                return Err(blocked(&notes_part, "ambiguous threaded comment fallback"));
            };
            if !inserting
                || !moved
                || crate::images::walk(client)
                    .chain(crate::images::walk(fallback))
                    .any(|node| node.is(MC_ALTERNATE_CONTENT))
            {
                return Err(blocked(&notes_part, "threaded comment fallback"));
            }
            thread_moves.push(ThreadMove {
                from: at,
                to: target,
                fallback,
            });
        }
        if moved {
            for comment in comments {
                let before = comment
                    .attr(xml::attr("ref"))
                    .expect("validated comment reference");
                comment_edits.replace(comment, "comment@ref", before, target.to_string())?;
            }
            let before = text_span(&vml_doc, field)
                .expect("validated note coordinate")
                .trim();
            shape_edits.replace(field, coordinate, before, shifted.to_string())?;
        }
        for (position, after) in corners {
            shape_edits.replace(
                anchor,
                "Anchor",
                raw_fields[position].trim(),
                after.to_string(),
            )?;
        }
    }
    if !comment_edits.patches.is_empty() || !shape_edits.patches.is_empty() {
        xml::require_owner(pkg, &notes_part, sheet)?;
        xml::require_owner(pkg, &vml_part, sheet)?;
    }
    let thread_edits =
        plan_thread_moves(pkg, sheet, thread_index, &thread_moves, &notes, &notes_part)?;
    Ok([comment_edits.finish(), shape_edits.finish(), thread_edits]
        .into_iter()
        .flatten()
        .collect())
}
