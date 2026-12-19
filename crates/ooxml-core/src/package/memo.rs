//! The two keys of derived-state memos (ADR-0032 §1–§2): [`SourceId`] names an
//! immutable text, [`PartRev`] a part's current content. All `#[doc(hidden)]`:
//! the format crates use them, the public API does not change.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::Package;
use crate::error::Result;
use crate::xml::XmlDocument;

/// One process-wide counter for archive ids and revision numbers (§4: an
/// `AtomicU64`, as `DocToken`; wasm32 has 64-bit atomics). Starts at 1, so a
/// part that no method has changed has revision number 0.
pub(crate) fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Names the bytes of one archive (§3). Never used for other bytes: the Journal
/// keeps the Base's bytes and their id as one value.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArchiveId(u64);

impl ArchiveId {
    /// A fresh id, never drawn before in this process.
    pub fn fresh() -> Self {
        ArchiveId(next_id())
    }
}

/// Names an immutable text: an entry of an archive, `(ArchiveId, entry)`.
///
/// The entry is the zip entry's index, which in given archive bytes is a
/// function of the part name: `(ArchiveId, index)` is ADR-0032's `(ArchiveId,
/// part name)` without the string. A tree parsed from any other bytes gets an
/// id of a fresh `ArchiveId`, which no memo holds.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceId {
    archive: ArchiveId,
    entry: u32,
}

impl SourceId {
    pub(crate) fn entry(archive: ArchiveId, index: usize) -> Self {
        SourceId { archive, entry: u32::try_from(index).expect("a zip has fewer than 2^32 entries") }
    }

    /// A source id no other text has.
    pub(crate) fn fresh() -> Self {
        SourceId { archive: ArchiveId::fresh(), entry: 0 }
    }

    /// The archive the text is an entry of.
    pub fn archive(self) -> ArchiveId {
        self.archive
    }
}

/// A part's current content (§1): `Original` exactly when
/// [`Package::write_to`] raw-copies the part's original entry, `Edited(n)`
/// otherwise, with `n` drawn from one process-wide counter at each change.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartRev {
    /// The part reads through to this original entry.
    Original(SourceId),
    /// The part's content is not its original entry's.
    Edited(u64),
}

/// A memo of parts' current contents, keyed by [`PartRev`] (§1, §2's borrow
/// rule). It is filled only through `&Package`, so no `&mut XmlDocument`
/// borrow of the package can be alive while a value is computed and stored.
/// The closure sees only the keyed part (a [`PartView`]), so it cannot read a
/// part whose revision is not in the key (PR #635 m1). A value derived from
/// two parts keys by both revisions outside this type.
///
/// ```compile_fail
/// # use ooxml_core::{Package, PartMemo};
/// # fn f(pkg: &Package, memo: &mut PartMemo<Vec<u8>>) {
/// // the closure gets a `PartView` of the keyed part, not the package:
/// memo.get_or_insert_with(pkg, "xl/sharedStrings.xml", |p: &Package| p.read_part("xl/_rels/workbook.xml.rels").unwrap());
/// # }
/// ```
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct PartMemo<T> {
    entries: HashMap<String, (PartRev, T)>,
}

/// One part of a package, read through `&Package`: what a [`PartMemo`]
/// closure may read.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct PartView<'a> {
    pkg: &'a Package,
    name: &'a str,
}

impl<'a> PartView<'a> {
    /// The part's name.
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// [`Package::read_part`] of this part.
    pub fn read(&self) -> Result<Vec<u8>> {
        self.pkg.read_part(self.name)
    }

    /// [`Package::parsed_part`] of this part.
    pub fn parsed(&self) -> Option<&'a XmlDocument> {
        self.pkg.parsed_part(self.name)
    }
}

impl<T> Default for PartMemo<T> {
    fn default() -> Self {
        PartMemo { entries: HashMap::new() }
    }
}

impl<T> PartMemo<T> {
    /// The value for `part`'s current revision, computed by `f` when the
    /// stored one was computed under another revision (or none is stored).
    /// `None` when the package has no such part.
    pub fn get_or_insert_with(&mut self, pkg: &Package, part: &str, f: impl FnOnce(PartView<'_>) -> T) -> Option<&T> {
        let rev = pkg.part_rev(part)?;
        if self.entries.get(part).is_none_or(|(r, _)| *r != rev) {
            let value = f(PartView { pkg, name: part });
            self.entries.insert(part.to_owned(), (rev, value));
        }
        self.entries.get(part).map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests;
