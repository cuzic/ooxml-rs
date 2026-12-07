//! ADR-0024 C6 span-walk spike, ooxml-xlsx half (throwaway). Mounted as
//! `crate::spike_c6` under the `spike-c6` feature.
//!
//! `serialize` replaces `shadow.to_bytes()` in the Journal's save (step 6) and
//! rebases the shadow in the same walk (step 7), when the spike is on
//! (`OOXML_SPIKE_C6=1`, or `set_enabled(true)` on this thread). The shadow is
//! then kept as the new Base's tree: no reopen, no reparse.

use std::cell::Cell;

use ooxml_core::xml::WalkStats;

use crate::error::Result;
use crate::workbook::Workbook;

thread_local! {
    static FORCED: Cell<Option<bool>> = const { Cell::new(None) };
    /// The last walk's counters (the measurement reads them).
    /// Time of the base-counts re-read after the last rebase save (ms).
    pub(crate) static COUNTS_MS: Cell<f64> = const { Cell::new(0.0) };
    pub(crate) static LAST: Cell<Option<WalkStats>> = const { Cell::new(None) };
}

pub(crate) fn set_enabled(on: Option<bool>) {
    FORCED.with(|f| f.set(on));
}

pub(crate) fn enabled() -> bool {
    FORCED.with(Cell::get).unwrap_or_else(|| std::env::var_os("OOXML_SPIKE_C6").is_some_and(|v| v == "1"))
}

impl Workbook {
    /// `to_bytes` that rebases the workbook on its own output. What a fresh
    /// open would not carry is reset here: the session's removed-part history.
    /// (Derived state the Journal's oracle 13 lists is NOT audited by the spike.)
    pub(crate) fn to_bytes_rebase(&mut self) -> Result<(Vec<u8>, WalkStats)> {
        self.check_poisoned()?;
        let (bytes, st) = self.pkg.to_bytes_rebase()?;
        self.removed_sheet_ids.clear();
        // a fresh open has no active registry; the first write re-activates it from the tree
        self.registries = Default::default();
        Ok((bytes, st))
    }
}

/// Step 6 (and 7 when the spike is on). The `bool` says the shadow was rebased.
pub(crate) fn serialize(shadow: &mut Workbook) -> Result<(Vec<u8>, bool)> {
    if enabled() {
        let (bytes, st) = shadow.to_bytes_rebase()?;
        LAST.with(|l| l.set(Some(st)));
        Ok((bytes, true))
    } else {
        Ok((shadow.to_bytes()?, false))
    }
}
