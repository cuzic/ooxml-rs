//! Layer 2 half of ADR-0024 C6 (`rebase_after_save`): serialize a tree and
//! record where every node and text lands in the output, then make the output
//! the tree's parse source.
//!
//! Two steps, so that a failure leaves the tree exactly as it was:
//!
//! 1. [`XmlDocument::serialize_for_rebase`] is `&self`. It renders what
//!    [`XmlDocument::serialize`] renders and appends one [`Rec`] per element it
//!    visits and per text it writes: a clean subtree that is copied from the
//!    source whole is one record (its new start; the rest of its spans move by
//!    the same delta); a node that is re-rendered, or whose tags are copied and
//!    whose children are walked, carries its new open/close offsets; each text
//!    written inside such a node carries its output range. The records are a
//!    pre-order stream of about one entry per re-rendered node and per clean
//!    subtree root, not per node of the tree.
//! 2. [`XmlDocument::apply_rebase`] is infallible. It replays the same
//!    traversal over the records, moves every span of a copied subtree by its
//!    delta, gives each re-rendered node and text its output span, clears every
//!    dirty flag, counter and edit-time preference, and repoints (or copies)
//!    every source-backed value from the old source to the output so that the
//!    old source can be freed.
//!
//! The walker mirrors `write::write_node` and `write::write_child`; the tests
//! compare its output with [`XmlDocument::serialize`] on random trees.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use super::{Children, CompactSpan, FLAG_BIT, MAX_SPAN_OFFSET, RawNode, ac_bit};
use crate::name::QName;
use crate::xml::write::{escape_text, render_open_tag, render_preserved_tag};
use crate::xml::{DocToken, RawItem, XmlDocument};

/// Why a saved output cannot become the package's original. The bytes are still
/// [`Package::to_bytes`](crate::Package::to_bytes)'s; the caller fails the save
/// (ADR-0029: there is no reopen to fall back to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RebaseDeclineReason {
    /// The tree holds elements whose children are built on demand
    /// ([`ParseOptions::defer`](crate::xml::ParseOptions::defer)): their spans
    /// live in a second source and are not tracked (ADR-0024 C6, decision 3).
    DeferredNodes,
    /// The output is longer than the largest span offset (2 GiB - 1 byte).
    SpanLimit,
    /// `[Content_Types].xml` or the package relationships of the output
    /// cannot be read (a reopen would refuse the output too).
    RegistryUnreadable,
    /// The output's parts add up to more than the package's
    /// `max_package_bytes` (a reopen would refuse it with `PackageTooLarge`).
    PackageTooLarge,
    /// The package relationships use the ECMA-376 Strict namespace (a reopen
    /// would refuse the output with `StrictNotSupported`).
    StrictPackage,
    /// The output's zip does not match the package's parts.
    OutputUnreadable,
    /// A part the save wrote (a re-rendered tree or replaced bytes) is longer
    /// than the package's `max_part_bytes`: an open of the output would refuse
    /// to read it with `PartTooLarge`. A part copied from the original
    /// unchanged is not checked (ADR-0029 §0, decision 4).
    PartTooLarge,
}

impl std::fmt::Display for RebaseDeclineReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RebaseDeclineReason::DeferredNodes => f.write_str("the tree has deferred (build-on-demand) elements"),
            RebaseDeclineReason::SpanLimit => f.write_str("the output exceeds the XML span limit"),
            RebaseDeclineReason::RegistryUnreadable => f.write_str("a registry part of the output cannot be read"),
            RebaseDeclineReason::PackageTooLarge => f.write_str("the output exceeds the package size limit"),
            RebaseDeclineReason::StrictPackage => f.write_str("the output is an ECMA-376 Strict package"),
            RebaseDeclineReason::OutputUnreadable => f.write_str("the output's zip does not match the package's parts"),
            RebaseDeclineReason::PartTooLarge => f.write_str("a part the save wrote exceeds the part size limit"),
        }
    }
}

/// One step of the pre-order traversal, in output offsets.
#[derive(Clone, Copy, Debug)]
enum Rec {
    /// An element copied from the source whole (or a clean one): its new start.
    Copy { start: u32 },
    /// An element that was rendered or whose tags were copied; `close_end` is
    /// zero when it has no close tag. `open_copied`: the open tag is the
    /// source's bytes, moved as they are.
    Node { start: u32, open_end: u32, close_start: u32, close_end: u32, open_copied: bool },
    /// A text or CDATA written inside a `Node`.
    Text { start: u32, end: u32 },
}

/// What [`XmlDocument::serialize_for_rebase`] recorded: enough to make the
/// output the tree's source later. Holds the old source until applied or
/// dropped.
#[derive(Debug)]
pub(crate) struct SpanPlan {
    old: Arc<str>,
    new: Arc<str>,
    recs: Vec<Rec>,
}

impl SpanPlan {
    /// Does applying the plan give the tree a source other than its own?
    #[cfg(test)]
    pub(crate) fn moves_source(&self) -> bool {
        !Arc::ptr_eq(&self.old, &self.new)
    }

    /// The source this plan was recorded against.
    pub(crate) fn old_source(&self) -> &Arc<str> {
        &self.old
    }
}

struct Walk<'a> {
    src: &'a str,
    out: String,
    recs: Vec<Rec>,
}

impl Walk<'_> {
    fn node(&mut self, node: &RawNode) -> Result<(), RebaseDeclineReason> {
        let src = self.src;
        let start = self.out.len();
        let span = node.span();
        if let Some(s) = span
            && !node.subtree_dirty()
        {
            self.out.push_str(&src[s.start..s.end()]);
            self.recs.push(Rec::Copy { start: start as u32 });
            return Ok(());
        }
        let Children::Built(children) = &node.children else {
            return Err(RebaseDeclineReason::DeferredNodes);
        };
        let empty = children.is_empty();
        let rerender = node.own_dirty() || span.is_none_or(|s| s.close.is_none() && !empty);
        let preserved = rerender
            && node.preserves_attribute_spelling()
            && span.is_some_and(|s| render_preserved_tag(&mut self.out, &src[s.start..s.open_end], node, || empty).is_some());
        if rerender {
            if !preserved {
                render_open_tag(&mut self.out, node, empty);
            }
        } else {
            let s = span.expect("a node with clean tags has a span");
            self.out.push_str(&src[s.start..s.open_end]);
        }
        let open_end = self.out.len();
        let slot = self.recs.len();
        self.recs.push(Rec::Copy { start: 0 });
        for child in children {
            match child {
                RawItem::Element(n) => self.node(n)?,
                RawItem::Text(t) => {
                    let at = self.out.len();
                    match t.span() {
                        Some(r) => self.out.push_str(&src[r]),
                        None if t.cdata => {
                            self.out.push_str("<![CDATA[");
                            self.out.push_str(&t.value.replace("]]>", "]]]]><![CDATA[>"));
                            self.out.push_str("]]>");
                        }
                        None => escape_text(&mut self.out, &t.value),
                    }
                    self.recs.push(Rec::Text { start: at as u32, end: self.out.len() as u32 });
                }
                RawItem::Markup(m) => self.out.push_str(&m.raw),
            }
        }
        let close = match span.and_then(|s| s.close) {
            Some((s, e)) if preserved || !rerender => {
                let at = self.out.len();
                self.out.push_str(&src[s..e]);
                (at, self.out.len())
            }
            _ if rerender && !empty => {
                let at = self.out.len();
                let _ = write!(self.out, "</{}>", node.name.display());
                (at, self.out.len())
            }
            _ => (0, 0),
        };
        self.recs[slot] = Rec::Node {
            start: start as u32,
            open_end: open_end as u32,
            close_start: close.0 as u32,
            close_end: close.1 as u32,
            open_copied: !rerender,
        };
        Ok(())
    }
}

/// State of one replay.
struct Apply<'a> {
    recs: std::slice::Iter<'a, Rec>,
    old: &'a Arc<str>,
    new: &'a Arc<str>,
    /// The element counts a fresh parse of the output would report.
    census: &'a mut [(QName, usize)],
}

impl Apply<'_> {
    fn count(&mut self, node: &RawNode) {
        for (q, n) in self.census.iter_mut() {
            if node.name.is(*q) {
                *n += 1;
            }
        }
    }
}

fn moved(x: usize, delta: isize) -> u32 {
    (x as isize + delta) as u32
}

impl RawNode {
    fn built_children_mut(&mut self) -> &mut Vec<RawItem> {
        match &mut self.children {
            Children::Built(children) => children,
            Children::Deferred(_) => unreachable!("a tree with deferred elements is declined before the walk"),
        }
    }

    /// Drops every attribute-spelling preference below (and at) this node.
    /// A tree with no edits is not walked by the rebase, but a lens can set
    /// the preference without dirtying it ([`crate::LensMut::preserve_attribute_spelling`]),
    /// and a reopen of the output has none.
    fn clear_spelling_preferences(&mut self) {
        self.span.start &= MAX_SPAN_OFFSET;
        let children = match &mut self.children {
            Children::Built(children) => Some(children),
            Children::Deferred(deferred) => deferred.children.get_mut(),
        };
        for child in children.into_iter().flatten() {
            if let RawItem::Element(n) = child {
                n.clear_spelling_preferences();
            }
        }
    }

    /// The counters of a fresh parse: nothing is dirty and the element list is
    /// the source's.
    fn settle_children(&mut self) {
        if !mutated!(DirtyCountKept) {
            self.dirty_children = 0;
            self.elem_delta = 0;
        }
    }

    /// The `AlternateContent` hint as a fresh parse sets it: exact. (A copied
    /// subtree keeps its hint: nothing in it changed, and a hint left true by
    /// an earlier edit is only conservative.)
    fn settle_alternate_content(&mut self) {
        let ac = if mutated!(AcHintKept) {
            self.span.close_start & FLAG_BIT != 0
        } else {
            self.built_children_mut().iter().any(|c| ac_bit(c) != 0)
        };
        self.span.close_start = (self.span.close_start & MAX_SPAN_OFFSET) | if ac { FLAG_BIT } else { 0 };
    }

    fn relocate_attrs(&mut self, a: &Apply<'_>, from: Option<&Range<usize>>, delta: isize) {
        if from.is_some() && mutated!(AttrsNotRelocated) {
            return;
        }
        for attr in &mut self.attrs {
            attr.value.relocate(a.old, a.new, from, delta);
        }
    }

    /// A clean subtree that was copied from `from` (its old element range)
    /// with every offset moved by `delta`.
    fn shift_copied(&mut self, delta: isize, from: &Range<usize>, a: &mut Apply<'_>) {
        let old = self.span.expand().expect("a copied element has a span");
        let delta = if mutated!(ShiftSkipped) { 0 } else { delta };
        let close_delta = if mutated!(CloseNotShifted) { 0 } else { delta };
        self.span = CompactSpan {
            start: moved(old.start, delta),
            open_end: moved(old.open_end, delta),
            close_start: (self.span.close_start & FLAG_BIT) | old.close.map_or(0, |c| moved(c.0, close_delta)),
            close_end: old.close.map_or(0, |c| moved(c.1, close_delta)),
        };
        a.count(self);
        self.relocate_attrs(a, Some(from), delta);
        for child in self.built_children_mut() {
            match child {
                RawItem::Element(n) => n.shift_copied(delta, from, a),
                RawItem::Text(t) => {
                    let text_delta = if mutated!(TextNotShifted) { 0 } else { delta };
                    if let Some(r) = t.span() {
                        t.span = [moved(r.start, text_delta), moved(r.end, text_delta)];
                    }
                    t.value.relocate(a.old, a.new, Some(from), delta);
                }
                RawItem::Markup(m) => m.raw.relocate(a.old, a.new, Some(from), delta),
            }
        }
        self.settle_children();
    }

    /// Replays the walk of [`Walk::node`] over this node.
    fn apply_rebase(&mut self, a: &mut Apply<'_>) {
        match *a.recs.next().expect("the records cover the tree") {
            Rec::Copy { start } => {
                let old = self.span.expand().expect("a copied element has a span");
                self.shift_copied(start as isize - old.start as isize, &(old.start..old.end()), a);
            }
            Rec::Node { start, open_end, close_start, close_end, open_copied } => {
                a.count(self);
                match self.span.expand() {
                    Some(old) if open_copied => {
                        self.relocate_attrs(a, Some(&(old.start..old.open_end)), start as isize - old.start as isize);
                    }
                    _ => self.relocate_attrs(a, None, 0),
                }
                for child in self.built_children_mut() {
                    match child {
                        RawItem::Element(n) => n.apply_rebase(a),
                        RawItem::Text(t) => {
                            let Some(&Rec::Text { start, end }) = a.recs.next() else {
                                unreachable!("the records cover the texts")
                            };
                            match t.span() {
                                Some(r) => t.value.relocate(a.old, a.new, Some(&r), start as isize - r.start as isize),
                                None => t.value.relocate(a.old, a.new, None, 0),
                            }
                            t.span = [start, end];
                        }
                        RawItem::Markup(m) => m.raw.relocate(a.old, a.new, None, 0),
                    }
                }
                let start = if mutated!(SpellingFlagKept) { start | (self.span.start & FLAG_BIT) } else { start };
                self.span = CompactSpan { start, open_end, close_start, close_end };
                self.settle_alternate_content();
                self.settle_children();
            }
            Rec::Text { .. } => unreachable!("an element is not a text"),
        }
    }
}

impl XmlDocument {
    /// Serializes like [`Self::serialize`] and records what
    /// [`Self::apply_rebase`] needs to make the output this tree's source.
    /// Changes nothing. A tree with nothing dirty serializes to its source and
    /// records nothing.
    ///
    /// # Errors
    ///
    /// [`RebaseDeclineReason`]: the tree cannot be rebased (the caller can
    /// still use [`Self::serialize`]).
    pub(crate) fn serialize_for_rebase(&self) -> Result<(Arc<str>, SpanPlan), RebaseDeclineReason> {
        if !self.is_dirty() {
            let plan = SpanPlan { old: self.source.clone(), new: self.source.clone(), recs: Vec::new() };
            return Ok((self.source.clone(), plan));
        }
        if self.has_deferred {
            return Err(RebaseDeclineReason::DeferredNodes);
        }
        debug_assert!(self.root.dirty_counts_consistent(), "a dirty-child count is out of step with the tree");
        let src: &str = &self.source;
        let mut walk = Walk { src, out: String::with_capacity(src.len() + 64), recs: Vec::new() };
        let span = self.root.span().expect("the root element is always parsed");
        walk.out.push_str(&src[..span.start]);
        walk.node(&self.root)?;
        walk.out.push_str(&src[span.end()..]);
        if walk.out.len() > MAX_SPAN_OFFSET as usize {
            return Err(RebaseDeclineReason::SpanLimit);
        }
        // An edit that changed nothing leaves the source as it is: keep its
        // allocation instead of making a second one.
        let new: Arc<str> = if walk.out == src { self.source.clone() } else { Arc::from(walk.out) };
        Ok((new.clone(), SpanPlan { old: self.source.clone(), new, recs: walk.recs }))
    }

    /// Drops every attribute-spelling preference in the tree, which
    /// [`LensMut::preserve_attribute_spelling`](crate::LensMut::preserve_attribute_spelling)
    /// can set on a tree that is not dirty. Used for the trees a rebase does not walk.
    pub(crate) fn clear_spelling_preferences(&mut self) {
        if !mutated!(SpellingFlagKept) {
            self.root.clear_spelling_preferences();
        }
    }

    /// Makes the output of [`Self::serialize_for_rebase`] this tree's parse
    /// source, as if the output had just been parsed: every node and text has
    /// its span in the output, no dirty flag or edit-time preference is set,
    /// and nothing refers to the old source any more. The tree's identity
    /// changes: a same-part copy taken before is refused afterwards.
    ///
    /// The caller guarantees the tree is as it was when the plan was
    /// recorded (the package's generation check does).
    pub(crate) fn apply_rebase(&mut self, plan: SpanPlan) {
        if plan.recs.is_empty() {
            // Nothing was dirty: nothing moves. A preference set without an
            // edit is still dropped, as a reopen would have none.
            self.clear_spelling_preferences();
            return;
        }
        assert!(Arc::ptr_eq(&self.source, &plan.old), "the rebase plan belongs to another source");
        let mut census: Vec<(QName, usize)> = self.census.iter().map(|&(q, _)| (q, 0)).collect();
        let mut apply = Apply { recs: plan.recs.iter(), old: &plan.old, new: &plan.new, census: &mut census };
        self.root.apply_rebase(&mut apply);
        debug_assert!(apply.recs.next().is_none(), "every record is used");
        if !mutated!(CensusKept) {
            self.census = census.into_boxed_slice();
        }
        if !mutated!(SourceNotSwapped) {
            self.source = plan.new;
        }
        if !mutated!(TokenKept) {
            self.token = DocToken::new();
        }
    }
}

#[cfg(test)]
mod tests;
