//! Test-only counts of the reads and whole passes the workbook layer does (ADR-0024, "the save's
//! reads are pinned by count"): `journal/tests/read_counts.rs` pins them for fixed op sequences, so
//! a change that undoes a speed-up (a memo not taken, a narrowed rebuild not taken) fails a test
//! even though the output is the same. Thread-local, so tests running in parallel do not mix.

use std::cell::Cell;

/// What was read or rebuilt.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Read {
    /// `Loaded::load` without reuse: the whole index rebuild of an open, a reopen or a whole
    /// structural rebuild (every census sheet scanned, the sheet list and names read).
    WholeLoad = 0,
    /// A census sheet scanned for its formulas (`census::scan_sheet`, `scan_parsed_sheet`).
    Census,
    /// A sheet context loaded (`Workbook::load_context`: the sheet parsed, merges and tables).
    Context,
    /// A row index built (`SheetIndex::build`).
    Index,
    /// A part the style registry's activation scanned for its ids (not taken from a memo).
    StylePart,
    /// A sheet scanned for its largest `s` and its `t="s"` count (`registry::scan_sheet`).
    SheetScan,
    /// A census sheet the string registry's count read again (activation, `base_sst_counts`).
    SstSheet,
    /// A part a sheet op's closed-world formula scan read (`delete_sheet`, `rename_sheet`).
    FormulaScan,
}

pub(crate) const NAMES: [&str; 8] = ["whole_load", "census", "context", "index", "style_part", "sheet_scan", "sst_sheet", "formula_scan"];

thread_local! {
    static COUNTS: Cell<[u32; 8]> = const { Cell::new([0; 8]) };
}

pub(crate) fn note(r: Read) {
    COUNTS.with(|c| {
        let mut a = c.get();
        a[r as usize] += 1;
        c.set(a);
    });
}

/// The counts on this thread so far.
pub(crate) fn get() -> [u32; 8] {
    COUNTS.get()
}
