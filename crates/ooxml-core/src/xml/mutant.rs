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
}

thread_local! {
    static ACTIVE: Cell<Option<Mutant>> = const { Cell::new(None) };
}

/// Is `m` switched on in this thread?
pub(crate) fn on(m: Mutant) -> bool {
    ACTIVE.with(|a| a.get() == Some(m))
}

/// Runs `f` with `m` switched on; whether it panicked.
pub(crate) fn panics_with(m: Mutant, f: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    ACTIVE.with(|a| a.set(Some(m)));
    let r = std::panic::catch_unwind(f);
    ACTIVE.with(|a| a.set(None));
    r.is_err()
}
