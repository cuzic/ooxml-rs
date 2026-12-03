# PR #273 — Opus review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: impl/pptx-bar-chart-cache @ 74772475a0c96f9fdd15116508056f0fc07d2a04

converged: yes

PR #273, impl/pptx-bar-chart-cache @ 74772475a0c96f9fdd15116508056f0fc07d2a04. converged: yes (Blocker 0 / Major 0 / Minor 0 / nit 1). The API and tests conform to ADR-0027 in the paths reviewed. Merge still requires all exact-head CI to be green.

## Findings

- n1 (nit, `crates/ooxml-pptx/src/chart_cache.rs`): scalar_attr does not call validate_scope, so a foreign or AlternateContent child inside c:idx, c:order or c:ptCount is refused as ChartCacheMalformed, while other data-path nodes give UnsupportedContent. Still a refusal; found by reading, not probed. No change required.

## Verification

- Read the full PR diff against ADR-0027 and the SmartArt lookup precedent.
- Scratch clone at the exact SHA: cargo test -p ooxml-pptx --test chart_cache: 6 passed, 1 ignored (pinned corpus).
- 10 uncommitted scratch probes: entity/CDATA/comment/PI decoding, unknown entity, whitespace and empty strings, empty cache, format codes, mismatched cache and source variants, u32 overflow, lone dot, AlternateContent in c:v. Outcomes matched the ADR and saved bytes stayed identical.
- Not run here: mutations, corpus sweep, python-pptx oracle, workspace tests, clippy, codegen check. Mutation and corpus results are the PR author's claims.
- CI at time of writing: 74772475a0c96f9fdd15116508056f0fc07d2a04: test, clippy, codegen --check (Rust 1.99)=IN_PROGRESS; libreoffice=SUCCESS; XLSX package types (TypeScript 5.9.3)=SUCCESS; XLSX package tests (Node 26)=SUCCESS; pptx T3 read-back (python-pptx 1.0.2)=SUCCESS; docx registry read-back (python-docx 1.2.0)=SUCCESS; xlsx table read-back (openpyxl 3.1.5)=SUCCESS; Python binding (ubuntu-latest)=SUCCESS; Python binding (windows-latest)=SUCCESS
