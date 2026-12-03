# PR #296 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: test/core-uncached-package-limits @ 23be596bd2b338eef35c56d94b3c997373e5e808

converged: yes

PR #296 round 1, test/core-uncached-package-limits @ 23be596bd2b338eef35c56d94b3c997373e5e808. converged: yes (Blocker 0 / Major 0 / Minor 0 / nit 0). The test-only PR matches ADR-0010 section 5, the Stage 3a note and Issue #295. The mutation evidence is Codex's logs; I ran no mutations. The main CI job was in progress at last check, and the PR is a draft.

## Findings

No findings.

## Verification

- Scope: one commit, crates/ooxml-core/tests/package.rs only (+35), as Issue #295 requires.
- Package caps: package limits are 512 bytes and depth 1, explicit options 1024 and 4. The 525-byte part gives PartTooLarge { limit: 512 } and the nested part TooDeep { limit: 1 }. By reading, parse_current in package.rs takes the min of both limits.
- Metadata floor: [Content_Types].xml needs depth 2, so with a package depth of 1 the is_ok assertion depends on the floor in parse_current. Confirmed by reading, not by a mutation.
- Locality: after the calls every part is Raw, the generation is unchanged and to_bytes equals the bytes taken before. The comparison is with to_bytes before the calls, not with the input zip.
- My scratch clone at the exact SHA, own target: cargo test -p ooxml-core --all-features, 21 result lines seen, all ok with 0 failed. tests/package.rs: 44 passed, 1 ignored, including the new test.
- The author’s clean package-suite log (observed complete, built from the PR worktree in a separate target): 44 passed, 0 failed, 1 ignored.
- The author’s inflation-limit mutation log: new test FAILED at package.rs:1024, Ok(..) instead of PartTooLarge { limit: 512 }.
- The author’s depth-limit mutation log: new test FAILED at package.rs:1028, Ok(..) instead of TooDeep { limit: 1 }.
- Limit on the mutation evidence: when I looked, the Codex mutant tree was already restored and equal to the PR worktree, so I could not check the mutated source. The failing lines and values fit the claimed mutations.
- The discarded shared-target result was not used.
- CI on this SHA at last check: 8 of 9 jobs green, including both Python jobs and the PowerPoint oracle; 'test, clippy, codegen --check (Rust 1.99)' in progress. Mergeable.
- Not run: any mutation of my own, workspace tests, clippy, codegen check.
