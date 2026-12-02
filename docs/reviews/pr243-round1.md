# PR #243 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
Reviewed commit: 13a47c2d9c674c52d8d3d38150bbf557f435a517.

PR #243 at 13a47c2 (base fea97b1): 0 Blocker, 1 Major, 3 Minor. The CI job, the scratch script and the mutation evidence are sound: 42 !== 43 failed as intended, and the revert is clean (node-install.mjs blob f155f20 is identical to 52d9ea2). Major: the PR's own measurement shows the adapter's public writer.stream.read() returns only 1,081 of 8,095 bytes on Node 26.14 (all bytes on 25.9). It labels this 'fixture setup' and rewrites all 29 test call sites to collect the stream. Task #229 says a test or adapter defect must not be fixed in this PR: it goes under Open questions, with the test excluded and an issue number. The rewrite also removes the only coverage of the path ADR-0022 documents ('callers reading writer.stream'). Minors: the mutation proves only the node-install suite runs, not contract.test.js; wasm-bindgen-cli is reinstalled uncached on every run (~1m30s); the typed contract (stream: Writable) does not admit read() or collection at all (pre-existing).

## M1 — A Node 26 truncation in the adapter's public stream is relabelled 'fixture setup' and masked by rewriting the tests, against #229's rule

The EOCD failure is not fixture preparation: the bytes come from the adapter's public writer.stream, which ADR-0022 says callers read. On Node 26 a caller doing what the suite did before, a single read() after commit(), now silently gets a truncated ZIP. Upstream ExcelJS's default StreamBuf is believed to return all buffered data from read() with no size (verify against the pinned ExcelJS source), so this is a compatibility regression on the newest runtime. The PR fixes it on the test side, contrary to #229, and leaves no test or Open question tracking it.

Either (a) keep the collect-based rewrite only with the owner's explicit agreement, but add an 'Open questions' section and a new issue for the adapter's Node 26 read() behaviour (e.g. BufferedOutput concatenates on _final or overrides read() to drain), plus one focused assertion that a single writer.stream.read() returns the complete archive, skipped in ci-node.sh with that issue number as #229 requires; or (b) revert the test rewrite, exclude only the affected test in ci-node.sh with the issue number, and land the adapter fix separately. Also correct the PR body wording: 'fixture setup' → 'adapter stream read semantics on Node 26'.

- PR #243 body: 'One WorkbookWriter.stream.read() yielded 8,095 bytes including EOCD with Node 25.9.0, but only the first 1,081 bytes on Node 26.14.0 … Test assertions and package behavior are unchanged. No tests are excluded.'
- issue #229 scope 2: 'テストやアダプターの不具合が原因なら、直さずに PR 本文の Open questions に書き、そのテストだけを CI で一時的に外す。外す理由と Issue 番号はスクリプトに書く' / 'やらないこと: アダプターやテストの挙動の変更'
- packages/xlsx/src/exceljs-stream-writer-node.js:70-80 (BufferedOutput Duplex pushes each written chunk), :1397 (default stream when no filename/stream), :1411 (public getter)
- docs/adr/0022-rust-sheet-projection-and-js-adapter-generation.md:2343-2344 ('The optionless output keeps bytes in memory for callers reading writer.stream')
- git grep: 29 'stream.read()' sites in node-install.mjs at fea97b1, 0 at 13a47c2 (all replaced by collectStream); make-fixtures.py is not involved
- local probe (scratchpad dup.mjs, same Duplex pattern, Node 25.9.0): read() returns all buffered bytes for 3, 3×40 kB and 100 kB writes. Node 26 is not available locally; the 26.14 truncation is the PR's own measurement

## m1 — The mutation proves only one of the two suites runs

Cite the CI log line for contract.test.js (e.g. '# pass 88'), or note that set -euo pipefail plus node --test's exit status makes its failure fatal. A second temporary mutation is optional.

- 6fa66d3 changes node-install.mjs only
- packages/xlsx/test/ci-node.sh:20-21 (node node-install.mjs; node --test contract.test.js)
- PR body claims 88 contract tests passed; I could not fetch the job logs to confirm

## m2 — wasm-bindgen-cli is installed uncached on every run

Cache ~/.cargo/bin/wasm-bindgen keyed on the version, or use a prebuilt installer pinned to 0.2.130. Optional.

- .github/workflows/ci.yml:68-69 (cargo install wasm-bindgen-cli --version 0.2.130 --locked)
- PR body: about 1m30s of the 4m41s cold job

## m3 — (pre-existing) The typed contract does not admit what the tests and ADR rely on

TypeScript callers cannot call read() or collect stream as typed. This should be settled together with M1's adapter issue (type stream as Duplex/Readable when created by default).

- packages/xlsx/src/exceljs-node.d.ts:235 (readonly stream: Writable | undefined)
- the runtime value is a Duplex (exceljs-stream-writer-node.js:70)

## ok — Items checked and found sound



- git diff 52d9ea2 13a47c2 is empty (revert clean; blob f155f20)
- mutant job 142484649729 failed with 42 !== 43 (per task and PR body); clean and final-head Node jobs pass (gh pr checks)
- ci-node.sh: set -euo pipefail, mktemp scratch with trap cleanup, npm cache inside scratch, npm install --ignore-scripts --no-package-lock, python3 -I make-fixtures.py
- build outputs (packages/xlsx/wasm/, LICENSE copies) are gitignored
- files touched are within #229's allowed set; Swatinem/rust-cache as in other jobs; browser tests not added (estimate given)
- all 29 replacements change only the source of the bytes; the asserted values are unchanged
