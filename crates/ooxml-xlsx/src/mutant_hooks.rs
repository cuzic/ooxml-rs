//! Test-only mutant switches for code outside the Journal (ADR-0024 oracle 9,
//! J1g's ledger). Thread-local, so tests running in parallel do not see each
//! other's switch; a [`Guard`] sets one and clears it on drop.

use std::cell::Cell;

/// A deliberately wrong piece of the workbook layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hook {
    /// `restore_cell` keeps the dirty flags of the nodes it puts back (C2).
    KeepDirty,
    /// `restore_cell` does not put back the cell's census entry (round 8, M2).
    NoDerived,
    /// R3's strip test without array result cells (`adr_r3_formula_only`).
    FormulaOnly,
    /// C7 keeps `s="0"` on a created cell (`mutant_c7_created_keeps_s0`).
    C7KeepsS0,
    /// C4 does not return an unchanged `sharedStrings` part to its Base node (m1).
    NoSstReset,
    /// A Base row a structural op shifted counts as changed for attribute
    /// order (decision 7, J2b).
    ShiftedRowIsChanged,
    /// `restore_cell` drops an empty session row even when its snapshot saw the row (PR #302 M2).
    DropSeenRow,
    /// The style growth mark looks at `cellXfs` only (PR #302 round 1, m2/m3).
    OnlyCellXfsMark,
    /// A removed `row`'s `s` and `col`'s `style` are not counted as removed style uses (C6f follow-up 4).
    StyleUsesIgnoreRowCol,
    /// The `numFmtId`/`dxfId` text of what a delete removes is not counted (C6f follow-up 4).
    StyleUsesIgnoreText,
    /// The text memo's entry of a tree's source is taken for an edited (dirty) tree too
    /// (ADR-0024, the style scan memo).
    StyleScanReusesEdited,
    /// ADR-0032 §7: the text memo is looked up by part name instead of source id (a part restaged
    /// from other text takes the entry of the text it had; PR #605 m1 and #611 m2 re-expressed).
    TextMemoByName,
    /// ADR-0032 §7: the save does not carry the entries of the parts it raw-copies to their new
    /// source ids.
    TextMemoDropsKept,
    /// ADR-0024, "the save serializes an edited sheet once": the save carries a re-rendered sheet's
    /// entry of its old source to the output's text (was `RefreshTakesBaseMemo`).
    OutputTakesBaseEntry,
    /// ADR-0032 §7: a replay opens the fresh shadow under a fresh `ArchiveId`.
    ReplayUnderFreshArchiveId,
    /// An edited sheet's memo maximum survives a removed `s` equal to it (the style delta).
    StyleDeltaRemovedAtMax,
    /// The style delta takes `added` one below the memo's maximum as reaching it.
    StyleDeltaAddedBelowMax,
    /// The style delta takes only `added` above the memo's maximum as reaching it (a whole read
    /// when it is equal: correct, only slower).
    StyleDeltaAddedAboveMax,
    /// The style delta does not read the source content a node no longer writes.
    StyleDeltaIgnoresGaps,
    /// The style delta does not read the source tag of a re-rendered node.
    StyleDeltaIgnoresOldTag,
    /// The save's output entries keep the Base memo's ids for an edited census sheet (PR #611 M1).
    OutputMemoKeepsIds,
    /// ADR-0032 §7: `Workbook::views_only` is looked up by part name only, not by the tree's
    /// identity (a worksheet a registry edit restages keeps passing for its original's parse;
    /// was `ViewsOnlyKeptOnRegistryEdit`).
    ViewsOnlyByName,
    /// ADR-0032 §5, M8: the shared-string index is taken whatever the `sst` part's revision.
    SstIndexIgnoresSstRev,
    /// ADR-0032 §5, M10: the parked string registry is taken whatever the generation.
    ParkedIgnoresGeneration,
    /// ADR-0032 §5, M12: the table names are taken whatever the generation.
    TableNamesIgnoreGeneration,
    /// `commit_with_views` records a worksheet that was already detached in `views_only` too.
    ViewsOnlyTakesDetached,
    /// The save's `sst` activation takes the open's count for an edited sheet too (ADR-0024,
    /// "the first save's `sst` activation").
    SstScanReusesEdited,
    /// The `t="s"` count from the edits does not subtract what the serializer no longer writes.
    SstDeltaIgnoresRemoved,
    /// ADR-0030 D1: cut before rows with `N mod 1024 = 1` (revision 1's rule).
    ChunkModRows,
    /// ADR-0030 D1: the sheet header goes into the first row chunk.
    ChunkHeaderInFirstRows,
    /// ADR-0030 D1: the chunk boundaries are registered in `Workbook::from_bytes` only.
    ChunkRegisterOnlyFromBytes,
    /// `copy_sheet` copies the GUID source into its fork and does not move it back
    /// (ADR-0031 C1).
    CopyForkConsumesQueue,
}

thread_local! {
    static ON: Cell<Option<Hook>> = const { Cell::new(None) };
}

/// Whether `h` is switched on in this thread.
pub(crate) fn on(h: Hook) -> bool {
    ON.get() == Some(h)
}

/// Switches `h` on until dropped.
pub(crate) struct Guard;

impl Guard {
    pub(crate) fn set(h: Hook) -> Guard {
        ON.set(Some(h));
        Guard
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        ON.set(None);
    }
}
