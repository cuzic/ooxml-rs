//! Hand mutants of the C6 rebase (ADR-0024), switched on per thread by the
//! tests that must kill them. Compiled only for tests.

use std::cell::Cell;

/// A deliberate break of the rebase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mutant {
    /// A copied subtree's texts keep their old spans.
    TextNotShifted,
    /// A copied subtree's close tags keep their old offsets.
    CloseNotShifted,
    /// A copied subtree's offsets are not moved at all.
    ShiftSkipped,
    /// A copied subtree's attribute values keep pointing into the old source.
    AttrsNotRelocated,
    /// Values still point into the old source.
    OldSourceKept,
    /// The dirty-child count is kept.
    DirtyCountKept,
    /// The attribute-spelling preference is kept.
    SpellingFlagKept,
    /// The `AlternateContent` hint is kept.
    AcHintKept,
    /// The output is not made the source.
    SourceNotSwapped,
    /// The census is not recounted.
    CensusKept,
    /// The tree keeps its identity.
    TokenKept,
    /// The package keeps its old original.
    OldArchiveKept,
    /// The parts keep their old zip indexes.
    IndexesKept,
    /// The session's removal history is kept.
    RemovalHistoryKept,
    /// A detached part stays detached.
    DetachedKept,
    /// A replaced part stays replaced.
    ReplacedKept,
    /// A rebase of an earlier state is accepted.
    StaleAccepted,
    /// The generation is not bumped.
    GenerationKept,
    /// The attribute-spelling preference of a kept (clean) parsed part stays.
    SpellingKeptOnKeep,
    /// The open-time `max_package_bytes` check is skipped.
    SizeLimitIgnored,
    /// The compression of a rebased part is not read from the output.
    CompressionKept,
    /// The registries are not re-read from the output.
    RegistriesKept,
    /// The part size limit is checked on parts copied from the original too (ADR-0029 round 2 M1).
    PartLimitOnKeep,
    /// ADR-0030 D1: the chunked stream has no final `03 00` block.
    ChunkTerminatorDropped,
    /// ADR-0030 D1: the entry's CRC-32 is the first chunk's only.
    ChunkCrcFirstOnly,
    /// ADR-0030 D1: a chunk starts with the previous chunk compressed (in any save) as its dictionary.
    ChunkSharedDictionary,
    /// ADR-0030 D1: a short output buffer grows by small steps on the same compressor (not §1).
    ChunkGrowsInSteps,
    /// ADR-0030 D1: parts under 1 MiB are chunked too.
    ChunkAnySize,
    /// ADR-0030 D2: chunk outputs are assembled in the order the workers finish them.
    ChunkCompletionOrder,
    /// ADR-0030 D2: a short output calls `compress_vec` again on the same compressor instead of restarting.
    ChunkRetriesSameCompressor,
    /// Not a mutant: a test hook (ADR-0030 D2, PR #630 M1). Every worker thread fails to start.
    ChunkSpawnFails,
    /// ADR-0030 D3: a chunk whose key is in the table is reused without comparing its text.
    ChunkReuseSkipsCompare,
    /// ADR-0030 D3 (round 2 m3): the table is consulted whatever the tree's source and the
    /// detached flag, and its chunks are compared with the current tree's source.
    ChunkReuseAnySource,
    /// ADR-0030 D3: a rebase refused as stale has installed its tables already.
    ChunkTablesBeforeCheck,
    /// ADR-0030 D4 (m3): a table is reused whatever level it was written at.
    ChunkReuseAnyLevel,
    /// ADR-0032 G1: the named `Package` method changes a part without a new revision number.
    RevSkipped(&'static str),
    /// ADR-0032 G1: the revision counter is per package (a fork copies it), not per process.
    RevPerPackage,
    /// ADR-0032 G1: the rebase keeps the old `ArchiveId`.
    ArchiveIdKept,
    /// ADR-0032 G1: a re-rendered tree keeps its old `source_id` across the rebase.
    SourceIdKeptOnTree,
    /// ADR-0032 G1: a clone of a tree gets a fresh `source_id`.
    CloneDropsSourceId,
    /// ADR-0032 G1: the open under a given `ArchiveId` draws a fresh one.
    ArchiveIdIgnored,
}

thread_local! {
    static ACTIVE: Cell<Option<Mutant>> = const { Cell::new(None) };
}

/// Is `m` switched on in this thread?
pub(crate) fn on(m: Mutant) -> bool {
    ACTIVE.with(|a| a.get() == Some(m))
}

/// The mutant switched on in this thread, to carry into a worker thread.
pub(crate) fn active() -> Option<Mutant> {
    ACTIVE.with(Cell::get)
}

/// Switches `m` on (or every mutant off) in this thread.
pub(crate) fn set(m: Option<Mutant>) {
    ACTIVE.with(|a| a.set(m));
}

/// Runs `f` with `m` switched on; whether it panicked.
pub(crate) fn panics_with(m: Mutant, f: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    ACTIVE.with(|a| a.set(Some(m)));
    let r = std::panic::catch_unwind(f);
    ACTIVE.with(|a| a.set(None));
    r.is_err()
}
