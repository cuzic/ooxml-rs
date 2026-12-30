//! The text memo (ADR-0032 §5, G2): what the registries' activations read of a part's text, keyed
//! by the [`SourceId`] of that text. A text never changes, so an entry is never wrong; it only
//! becomes unreachable when no part reads that text any more, and the save prunes the entries of
//! an archive that is no longer the Base (§3). It replaces the style scan memo, the save's output
//! memo and the open's `t="s"` counts, and the rules about part states that guarded them.

use std::collections::HashMap;

use ooxml_core::{Package, PartRev, SourceId};

/// What a style or string activation read of one text: the largest `numFmtId` and
/// `dxfId`/`DxfId` (any XML part other than the styles part), the largest `s`/`style` and the
/// `t="s"` count (a census sheet). A field is `None` where it was not read; an entry the save
/// takes across the rebase for a re-rendered sheet has `max_s` from the edits, and no `shared`
/// or `ids` until the output's text is read (review n2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextScan {
    pub(crate) ids: Option<(u32, Option<u32>)>,
    pub(crate) max_s: Option<Option<u32>>,
    pub(crate) shared: Option<u64>,
}

impl TextScan {
    /// Fills the fields `other` has (both describe the same text).
    fn merge(&mut self, other: TextScan) {
        self.ids = other.ids.or(self.ids);
        self.max_s = other.max_s.or(self.max_s);
        self.shared = other.shared.or(self.shared);
    }
}

/// One memo per workbook (`Workbook::text_memo`), cloned by `fork` and moved into a replayed
/// shadow, which the Journal opens under the Base's `ArchiveId`.
#[derive(Clone, Debug, Default)]
pub(crate) struct TextMemo {
    entries: HashMap<SourceId, TextScan>,
    /// The `TextMemoByName` mutant: the source id each part's text was recorded under.
    #[cfg(any(test, feature = "test-support"))]
    by_name: HashMap<String, SourceId>,
}

impl TextMemo {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.by_name.clear();
    }

    /// The number of entries of `archive`.
    #[cfg(all(any(test, feature = "test-support"), feature = "fault-injection"))]
    pub(crate) fn entries_of(&self, archive: ooxml_core::ArchiveId) -> usize {
        self.entries.keys().filter(|k| k.archive() == archive).count()
    }

    /// The archives the entries belong to.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn archives(&self) -> std::collections::HashSet<ooxml_core::ArchiveId> {
        self.entries.keys().map(|k| k.archive()).collect()
    }

    pub(crate) fn get(&self, id: SourceId) -> Option<&TextScan> {
        self.entries.get(&id)
    }

    /// The entry of the part's current text, when that text is an immutable source's (a raw part
    /// or a clean tree).
    pub(crate) fn current(&self, pkg: &Package, name: &str) -> Option<&TextScan> {
        self.get(self.key(name, current(pkg, name))?)
    }

    /// The entry of the source of the part's tree (dirty or not), or of a raw part's text.
    pub(crate) fn source(&self, pkg: &Package, name: &str) -> Option<&TextScan> {
        self.get(self.key(name, source(pkg, name))?)
    }

    fn key(&self, name: &str, id: Option<SourceId>) -> Option<SourceId> {
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::TextMemoByName) {
            return self.by_name.get(name).copied();
        }
        let _ = name;
        id
    }

    /// Records `scan` as what was read of `name`'s current text, when that text is an entry of the
    /// package's original archive (an entry of another archive would never be looked up again).
    pub(crate) fn record(&mut self, pkg: &Package, name: &str, scan: TextScan) {
        if let Some(id) = current(pkg, name).filter(|id| id.archive() == pkg.archive_id()) {
            self.entries.entry(id).or_default().merge(scan);
            #[cfg(any(test, feature = "test-support"))]
            self.by_name.insert(name.to_owned(), id);
        }
    }

    /// After the core rebase (§3): records `output` (what the save took of each part's output
    /// text before it serialized, by part name) under the parts' new source ids. The Base's
    /// entries stay until [`TextMemo::prune`], so a save that fails after this keeps them.
    pub(crate) fn rekey(&mut self, pkg: &Package, output: Vec<(String, TextScan)>) {
        for (name, scan) in output {
            self.record(pkg, &name, scan);
        }
    }

    /// When the output becomes the Base (`publish`): drops every entry of another archive.
    pub(crate) fn prune(&mut self, archive: ooxml_core::ArchiveId) {
        self.entries.retain(|k, _| k.archive() == archive);
        #[cfg(any(test, feature = "test-support"))]
        self.by_name.retain(|_, k| k.archive() == archive);
    }
}

/// The source id of the part's current text: a raw part's entry, or a clean tree's source.
pub(crate) fn current(pkg: &Package, name: &str) -> Option<SourceId> {
    match pkg.parsed_part(name) {
        Some(d) => (!d.is_dirty()).then(|| d.source_id()),
        None => match pkg.part_rev(name)? {
            PartRev::Original(id) => Some(id),
            PartRev::Edited(_) => None,
        },
    }
}

/// The source id of the part's tree (dirty or not), or of a raw part's text.
fn source(pkg: &Package, name: &str) -> Option<SourceId> {
    match pkg.parsed_part(name) {
        Some(d) => Some(d.source_id()),
        None => current(pkg, name),
    }
}
