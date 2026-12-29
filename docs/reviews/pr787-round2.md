# PR #787 レビュー（Opus, round 2）

対象: loop-dg4a @ ed3da11720bc959a7b8dabeb71440f25ba8156be

## 結論（先に）
round 1 の M1 は解消した。`57-section-format.docx` への改名は manual_check・python-docx オラクル・lo-check の manifest で一致し、
expected.json の xml 検査は実際の出力と同じ件数になる。main の取り込み（ed3da117）の手での衝突解消は、
両側の追加をすべて残し、重複も消失も無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。手元で `docx_manual_check` を実行し、生成物の `.docx` の集合と expected.json の `docx/` キーが一致する（missing/extra とも空）。
  `57-section-format.docx` の `word/document.xml` は `w:sectPr` 2、`w:pgSz[@w:orient='landscape']` 1、`w:titlePg` 2
  （節 0 は `w:val="0"`、節 1 は値なし）で、本文に "Paragraph 1." と "Paragraph 4." がある。CI の `libreoffice` と
  `docx registry read-back (python-docx 1.2.0)` も pass。
- m1・m2: follow-up Issue #790 へ（この PR では扱わない）。

## 取り込み（ed3da117）の確認
`git show --remerge-diff ed3da117` と `git diff origin/main HEAD` で確かめた。
- `src/structure.rs`: main の `rich_depth_boundary` テストの後に dg4a の `Orientation`〜`format_section` が続く。どちらも欠けず、`impl Document` の閉じ括弧も正しい。
- `tests/structure.rs`: main の `rich_*`・`after_run_ignores_unlisted_children` などはそのまま、dg4a の `section_format_*` 9 本が末尾に残る。
  main 側の `use` から `Prop` を外し、dg4a 側の `use` に一本化（重複 import の解消、意味は同じ）。main との差分で消えた行はこの import 1 行だけ。
- `examples/manual_check.rs`: main の `56-formatted-runs` ブロックの後に `57-section-format` が入る。main との差分は追加のみ。
- `src/lib.rs`: `pub use structure::{…}` が 1 行に両側の名前（`BreakKind`/`NewParagraph`/`NewRun`/`RunPiece` と `Orientation`/`PageMargins`/`PageSize`/`Section`/`SectionFormat`）を持つ。
- `src/format.rs`: 単独の `use ooxml_schema::wml;` を消し、`wml::{self, SectionProperties, …}` に統合。`wml` の import は 1 か所。
- 生成物（`generated/wml.rs`、`codegen/report.txt`）: main との差分は dg4a の allowlist 追加 3 行に対応する追加だけ。
- 手元で `cargo test -p ooxml-docx --all-features`（全 pass、`rich_`/`section_format`/罫線/番号定義に当たるテスト 29 本を含む）と
  `cargo clippy -p ooxml-docx --all-targets --all-features -- -D warnings` が通った。

## Findings
なし。

## CI（レビュー時点）
`test, clippy, codegen --check (Rust 1.99)` は pending。それ以外（libreoffice、python-docx read-back、Python binding、Node 系など）は pass。
マージ前に Rust ジョブの緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
