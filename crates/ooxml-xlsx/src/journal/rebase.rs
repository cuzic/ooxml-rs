//! ADR-0024 C6c: bookkeeping of the Journal's rebase after a save. The
//! rebase itself is the Workbook's (`crate::rebase`); this module only counts
//! what the saves of a test did.

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Saves that rebased (vouched or full) on this thread.
    pub(crate) static OUTCOMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn note_outcome() {
    OUTCOMES.set(OUTCOMES.get() + 1);
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Saves that took the full rebuild (ADR-0029 §1, outcome 2) on this thread; each is
    /// also counted as rebased in [`OUTCOMES`].
    pub(crate) static FULL_OUTCOMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn note_full() {
    FULL_OUTCOMES.set(FULL_OUTCOMES.get() + 1);
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Why saves left the vouched path (the full rebuild) or failed on this thread, by [`Reason`].
    pub(crate) static REASONS: std::cell::Cell<[u32; 5]> = const { std::cell::Cell::new([0; 5]) };
}

/// Why a save left the vouched path: `CannotVouch` takes the full rebuild; the others fail
/// the save (ADR-0029 §1, outcome 3).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reason {
    /// the core declined (deferred node, unreadable registry, size, Strict, zip mismatch)
    CoreDeclined = 0,
    /// a part the rebase cannot vouch for was re-rendered, or the census has a block / `bx`
    /// (the full rebuild: counted here, and in `FULL_OUTCOMES` when it succeeds)
    CannotVouch = 1,
    /// the new `sst` counts could not be derived from R4 on a vouched plan (unreachable: such a
    /// plan is made `full`)
    SstCounts = 2,
    /// `rebase_after_save` failed
    RebaseErr = 3,
    /// the style counts of the rebased registry could not be read
    StyleCounts = 4,
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) const REASON_NAMES: [&str; 5] = ["core declined", "cannot vouch (part/census; full rebuild)", "sst counts", "rebase_after_save Err", "style counts"];

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn note_reason(r: Reason) {
    REASONS.with(|c| {
        let mut a = c.get();
        a[r as usize] += 1;
        c.set(a);
    });
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// The parts a "cannot vouch" save re-rendered that the rebase has no state
    /// for, by name, on this thread.
    pub(crate) static UNVOUCHED: std::cell::RefCell<std::collections::BTreeMap<String, u32>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn note_part(name: &str) {
    UNVOUCHED.with(|m| *m.borrow_mut().entry(name.to_owned()).or_default() += 1);
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// The "cannot vouch" saves by the set of part families they left unvouched
    /// (C6h tally), on this thread.
    pub(crate) static UNVOUCHED_SETS: std::cell::RefCell<std::collections::BTreeMap<String, u32>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// The family of a part the rebase has no state for (C6h tally).
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn family_of(part: &str) -> &'static str {
    let p = part.to_ascii_lowercase();
    if p.starts_with("xl/charts/") {
        "worksheet charts"
    } else if p.contains("vmldrawing") || p.contains("comments") || p.contains("persons/") || p.starts_with("xl/threadedcomments") {
        "comments/VML"
    } else if p.starts_with("xl/tables/") {
        "tables"
    } else if p.starts_with("xl/drawings/") || p.starts_with("xl/media/") {
        "images/drawings"
    } else if p.contains("/_rels/sheet") {
        "sheet rels"
    } else {
        "other"
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn note_set(parts: &[String]) {
    let mut fams: Vec<&str> = parts.iter().map(|p| family_of(p)).collect();
    fams.sort_unstable();
    fams.dedup();
    let key = if parts.is_empty() { "(census/other, no part)".to_owned() } else { fams.join(" + ") };
    UNVOUCHED_SETS.with(|m| *m.borrow_mut().entry(key).or_default() += 1);
}

/// How many "cannot vouch" saves re-rendered `xl/metadata.xml` (or any part
/// whose name contains `needle`), on this thread.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn unvouched_count(needle: &str) -> u32 {
    UNVOUCHED.with(|m| m.borrow().iter().filter(|(k, _)| k.contains(needle)).map(|(_, v)| *v).sum())
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: the rebase takes a re-rendered `xl/metadata.xml` without
    /// checking that the `cm` blocks the census was read against are kept.
    pub(crate) static SKIP_METADATA_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: every part under `xl/drawings/` and `xl/charts/` is vouched
    /// for by name, not only those a chart sheet reaches (C6f).
    pub(crate) static VOUCH_EVERY_DRAWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test switch: the chart-sheet bundle is not vouched for (every save that
    /// re-renders one takes the full rebuild, as before C6f). The "before" of the measurement.
    pub(crate) static NO_CHARTSHEET_BUNDLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: every re-rendered worksheet relationships part is vouched
    /// for, whatever relationship changed (C6g).
    pub(crate) static VOUCH_ANY_SHEET_RELS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: the Base's worksheet relationships are read as empty (C6g).
    pub(crate) static BASE_RELS_EMPTY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test switch: a worksheet's relationships part is never vouched for (every
    /// save that re-renders one takes the full rebuild, as before C6g). The "before" of the
    /// measurement.
    pub(crate) static NO_HYPERLINK_RELS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test switch: the comment parts are not vouched for (a save that
    /// re-renders one takes the full rebuild, as before C6h). The "before" of the measurement.
    pub(crate) static NO_COMMENT_PARTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: every part under `xl/drawings/` is vouched for by name, not
    /// only the comment parts (C6h, renamed in C6i: PR #546 n1).
    pub(crate) static VOUCH_EVERY_OBJECT_PART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test switch: the table parts are not vouched for (a save that re-renders
    /// one takes the full rebuild, as before C6i). The "before" of the measurement.
    pub(crate) static NO_TABLE_PARTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: every part under `xl/tables/` is vouched for by name, whatever
    /// names it (C6i).
    pub(crate) static VOUCH_EVERY_TABLE_PART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: a relationship vouches the part it names whatever the part's
    /// content type (comment and table parts; PR #546 m1).
    pub(crate) static IGNORE_CONTENT_TYPES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test switch: the worksheets' drawings and media are not vouched for (a save
    /// that re-renders one takes the full rebuild, as before C6j). The "before" of the measurement.
    pub(crate) static NO_DRAWING_PARTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test mutant: every part under `xl/media/` is vouched for by name, whatever
    /// names it (C6j).
    pub(crate) static VOUCH_EVERY_MEDIA_PART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
