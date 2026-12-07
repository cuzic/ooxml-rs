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
