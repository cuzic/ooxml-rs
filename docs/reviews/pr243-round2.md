# PR #243 — Opus review, round 2

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: ci/xlsx-node-tests @ 50022a1bff202c8fd7ef9fb71c08dc1820424eac

converged: yes

PR #243 round 2 at 50022a1: converged, 0 Blocker, 0 Major. The owner's comment #7305447902 (author_association OWNER) chose option (a) and narrowed #229's rule. M1 is fixed: the PR body is reworded, and a dedicated single-read test runs on Node <26 and is skipped on ≥26 with an explicit #245 message; #245's body records when to remove the skip. m1 is fixed: the Node 26 job log shows 'ℹ tests 88 / pass 88 / fail 0'. m2 is fixed: wasm-bindgen is cached at ~/.cargo/bin under the key wasm-bindgen-cli-Linux-X64-0.2.130 (first run a miss, then 'Cache saved'), with rust-cache cache-bin disabled. m3 is deferred to #245 as instructed. All 9 checks pass on 50022a1. Two nits remain; the PR is still a draft and must be marked ready before merge-pr. #252 is a follow-up that removes the skip.

## M1 — Adapter truncation tracked as a #245 exception with a dedicated single-read test

- owner comment 7305447902 (OWNER, cuzic): option (a); #229's rule amended for this point only
- node-install.mjs@50022a1:23-37: Node ≥26 → console.log 'SKIP … (#245)'; otherwise one writer.stream.read() after commit(), asserts a Buffer of at least 22 bytes, EOCD 0x06054b50 at length−22, reopens and checks creator; 'stream' and 'Workbook' bound at line 14 before use
- Node 26 job 142505795172 log: 'SKIP: WorkbookWriter.stream single read truncates the ZIP on Node 26+ (#245)'
- issue #245 body: section 'Regression coverage in PR #243' (remove the skip when fixed)
- PR body: 'fixture setup' wording replaced; Node 25.9 local PASS and a 100-byte-read mutation failing with 'single read must include the ZIP EOCD' are reported

## m1 — Contract suite gated in CI

- job 142505795172 log: 'ℹ tests 88', 'ℹ pass 88', 'ℹ fail 0'
- ci-node.sh: set -euo pipefail; node --test contract.test.js

## m2 — wasm-bindgen CLI cached by version

- ci.yml@50022a1: Swatinem/rust-cache cache-bin: false; actions/cache@v4 on ~/.cargo/bin/wasm-bindgen with key wasm-bindgen-cli-${runner.os}-${runner.arch}-0.2.130; install only on cache miss
- log: 'Cache not found …' then install, then 'Cache saved with key: wasm-bindgen-cli-Linux-X64-0.2.130'

## m3 — stream type to be settled with #245 per the owner spec

- PR body table row m3 → #245

## n1 — The non-skip branch of the single-read test never runs in CI

Accepted by the owner spec ('Node 25 で実行されて通ること' evidenced in the PR body). It becomes CI-enforced once #252 removes the skip; no action needed in #243.

- the only Node job is Node 26 (ci.yml xlsx-node), so lines 28-36 run only in local Node 25 runs

## n2 — PR is still a draft

Mark it ready for review before merge-pr. Merge order: #243 first, then #252 merges main and deletes the skip block, with its single-read assertions enforced by this Node 26 job.

- gh pr view 243: isDraft true, head 50022a1
