# PR #230 Opus review, round 2

対象: impl/0023-u2-workbook-writes @ 38ed09749ff2e9cc4a14bdd3aa73494afe7bc7a9
converged: yes

Validated read-only Claude Opus review, job c5cdfff9-73f8-4ad6-bdc0-dfaeb05a7c75.

The review found no new issue in the integration and no required pre-merge code change. Both round-1 Minor findings remain open in #238.

## m1 (Minor, tracked by #238)

EnsureDate(Some(kind)) still requests NumFormat::Builtin(14|21|22|46), and num_fmt_id (line 870) returns BuiltinNumFormatRedefined when the id is redefined. Only DefaultDate has a fallback. The U2 ADR note does not mention this refusal. Round 1 observed the refusal to be byte-identical, so it is over-refusal, not corruption.

## m2 (Minor, tracked by #238)

The mapping is correct (DateTimeKind/Duration => &DATE). The new calls appear in only two test files (fixed.rs, oracle1.rs), both unchanged by this merge on the U2 side, and neither asserts their fields(). J1b echo on main now also uses fields(), so the missing test matters slightly more.

## Verification

- gh and git ls-remote: PR head = 38ed0974; parents 73eb83b0 and 3dc01faa; main tip = 3dc01faa; MERGEABLE; isolated checkout clean at that head
- Remerge diff: one file (ADR-0023); only conflict markers removed and one blank separator line added. U2 section diffed identical to 73eb83b0, U3 section identical to 3dc01faa; HEAD deletes no ADR line from either parent
- fe4a95ea (round 1 target)..73eb83b0 adds only docs/reviews/pr230-round1.md
- HEAD vs 3dc01faa has the same 16-file, 829+/19- stat as 73eb83b0 vs merge base 6257d57a
- Read U2 source hunks (except the registry/format.rs classifier, relied on round 1) against main's J1b View/echo, finish_calc, compact_styles and extent changes: new calls go through fields()/push_key generically; no conflict found
- Issue #238: OPEN, specifies both m1 (custom-format fallback) and m2 (test); no follow-up PR found by search. It was opened from the cuzic account, which alone does not show whether the owner personally made the m1 decision
- CI at 2026-12-02T13:32:30Z: 6 pass; pending: 'test, clippy, codegen --check (Rust 1.99)', libreoffice, Python binding (windows-latest)
- Not run: local build, tests, mutations (out of scope)
