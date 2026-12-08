//! ADR-0024 C6c: bookkeeping of the Journal's rebase after a save. The
//! rebase itself is the Workbook's (`crate::rebase`); this module only counts
//! what the saves of a test did.

#[cfg(test)]
thread_local! {
    /// `(rebased, fell back to a reopen)` saves on this thread.
    pub(crate) static OUTCOMES: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(test)]
pub(crate) fn note_outcome(rebased: bool) {
    OUTCOMES.with(|c| {
        let (a, b) = c.get();
        c.set(if rebased { (a + 1, b) } else { (a, b + 1) });
    });
}

#[cfg(test)]
thread_local! {
    /// Why saves fell back to a reopen on this thread, by [`Reason`].
    pub(crate) static REASONS: std::cell::Cell<[u32; 5]> = const { std::cell::Cell::new([0; 5]) };
}

/// Why a save under `Rebase` fell back to the reopen.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reason {
    /// the core declined (deferred node, unreadable registry, size, Strict, zip mismatch)
    CoreDeclined = 0,
    /// a part the rebase cannot vouch for was re-rendered, or the census has a block / `bx`
    CannotVouch = 1,
    /// the new `sst` counts could not be derived from R4
    SstCounts = 2,
    /// `rebase_after_save` failed
    RebaseErr = 3,
    /// the style counts of the rebased registry could not be read
    StyleCounts = 4,
}

#[cfg(test)]
pub(crate) const REASON_NAMES: [&str; 5] = ["core declined", "cannot vouch (part/census)", "sst counts", "rebase_after_save Err", "style counts"];

#[cfg(test)]
pub(crate) fn note_reason(r: Reason) {
    REASONS.with(|c| {
        let mut a = c.get();
        a[r as usize] += 1;
        c.set(a);
    });
}

#[cfg(test)]
thread_local! {
    /// The parts a "cannot vouch" save re-rendered that the rebase has no state
    /// for, by name, on this thread.
    pub(crate) static UNVOUCHED: std::cell::RefCell<std::collections::BTreeMap<String, u32>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(test)]
pub(crate) fn note_part(name: &str) {
    UNVOUCHED.with(|m| *m.borrow_mut().entry(name.to_owned()).or_default() += 1);
}

/// How many "cannot vouch" saves re-rendered `xl/metadata.xml` (or any part
/// whose name contains `needle`), on this thread.
#[cfg(test)]
pub(crate) fn unvouched_count(needle: &str) -> u32 {
    UNVOUCHED.with(|m| m.borrow().iter().filter(|(k, _)| k.contains(needle)).map(|(_, v)| *v).sum())
}

#[cfg(test)]
thread_local! {
    /// Test mutant: the rebase takes a re-rendered `xl/metadata.xml` without
    /// checking that the `cm` blocks the census was read against are kept.
    pub(crate) static SKIP_METADATA_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Test mutant: every part under `xl/drawings/` and `xl/charts/` is vouched
    /// for by name, not only those a chart sheet reaches (C6f).
    pub(crate) static VOUCH_EVERY_DRAWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Test switch: the chart-sheet bundle is not vouched for (every save that
    /// re-renders one reopens, as before C6f). The "before" of the measurement.
    pub(crate) static NO_CHARTSHEET_BUNDLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Test mutant: every re-rendered worksheet relationships part is vouched
    /// for, whatever relationship changed (C6g).
    pub(crate) static VOUCH_ANY_SHEET_RELS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Test mutant: the Base's worksheet relationships are read as empty (C6g).
    pub(crate) static BASE_RELS_EMPTY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Test switch: a worksheet's relationships part is never vouched for (every
    /// save that re-renders one reopens, as before C6g). The "before" of the
    /// measurement.
    pub(crate) static NO_HYPERLINK_RELS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
