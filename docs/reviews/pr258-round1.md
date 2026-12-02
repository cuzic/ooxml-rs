# PR #258 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: impl/pptx-slide-advance @ fce708d10de626d6ab1d1ad567a8e9801b64141a

converged: no

impl/pptx-slide-advance @ fce708d10de626d6ab1d1ad567a8e9801b64141a: converged NO (Blocker 0, Major 2, Minor 2). No production-code defect found. M1: tests/advance.rs does not compile at fce708d; already fixed by f2363bd, which became the PR head during the review. M2 (open): several ancestor-chain refusals have no test, and 3 mutants survive there. Behaviour was correct in probes, so M2 needs tests only. Native Microsoft 365 check and pinned corpus sweep were still in progress per the PR body.

## M1 — tests/advance.rs does not compile at fce708d

zip 9.9.0 name() returns Result<Cow<str>, ZipError>; unchanged_other_parts compares and formats it directly. 5 compile errors on the pristine checkout. The CI test job at fce708d failed in step 'cargo test' with exit 101 (its log was not read). f2363bd changes only this helper, and the target then passes.

Location: crates/ooxml-pptx/tests/advance.rs:138-148

## M2 — Ancestor-chain refusals are partly untested

Surviving mutants: drop the layout/master root check; look only for direct ancestor transitions (ignore wrapped ones); accept duplicate layout/master relationships. Also no tests for missing or dangling relationships, an unparsable ancestor, or an unparsable layout rels part. AGENTS.md requires an Err => byte-identical test for each new refusal, and ADR-0026 acceptance item 2 lists unresolved and transition-bearing chains. A regression would return Ok with an inherited timer active. Probes showed all these cases currently return UnsupportedContent with unchanged bytes for both TIMER and DEFAULT.

Location: crates/ooxml-pptx/tests/advance.rs rejects_unproven_ancestors_for_both_requests; src/write/advance.rs verify_ancestors, ancestor_target

Add these cases to rejects_unproven_ancestors_for_both_requests, for both requests and both links.

## m1 — Python oracle compares other transition attributes by parsed value only

The whole start tag is masked, so a changed quote style or spelling of an untouched attribute passes the oracle. The Rust lexical test covers spelling.

Location: crates/ooxml-pptx/tests/oracle/advance.py

## m2 — LibreOffice expectations do not check trigger retention

The advance entries are {"text": []}. ADR-0026 acceptance item 4 asks to record retained timing if LibreOffice supports it; add an XPath check or record the result in the PR.

Location: tools/lo-check/expected.json
