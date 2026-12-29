# PR #846 レビュー（Opus, round 2）

対象: loop-du1 @ bcf88d1c00e260d55205d5f6df297e4a2094045a

## 結論（先に）
M1・m1・m2 は挙動で解消を確かめた。m1 の変更に副作用は無い（section 設定の無い plan は、修正前も修正後も base の
`w:sectPr` を変えない）。converged: yes（Blocker 0 / Major 0）。m3〜m5、n1、n2 は follow-up に回してよい。
マージは CI（「test, clippy, codegen --check」と libreoffice。push 時点で pending）の全緑を確かめてから。

## 前ラウンドの解消状況
- M1: 解消。手元の `tools/ci-affected-crates.sh --self-test` が緑（rc=0）。94 行目を修正前に戻すと round 1 と同じ文言で落ちる。
- m1: 解消。`a_plan_without_section_settings_needs_no_section_properties` は修正後に緑、`doc.rs` だけを修正前に戻すと落ちる（plan.rs:396）。
- m2: 解消。`version_is_checked_before_unknown_fields` は修正後に緑、`plan.rs` だけを修正前に戻すと落ちる（plan.rs:405）。
- m3〜m5、n1、n2: 未対応（Minor/nit のため収束は妨げない）。

## m1 の副作用の確認
- 新しいガードの条件（`page`/`type`/`titlePage`）は、`Section::format` が `SectionFormat` を作るときに読むフィールドと一致する。
  ほかのフィールドは format に入らないので、スキップしても失う設定は無い。
- 修正前でも、空の format での `format_section(0, …)` は path を見つけたあと `plan.props.is_empty()` で何も変えずに `Ok` を返していた
  （`structure.rs:1438`）。変わるのは、末尾に `w:sectPr` が無い base で `NoSectionProperties` を返さなくなった点だけ。
- プローブ（コミットしない）:
  - P1: `type`=oddPage・独自の `pgSz`/`pgMar`・`titlePg` を持つ base に、section 設定の無い plan で段落を 1 つ足す →
    出力の `w:sectPr` は base とバイト単位で同一。ブロックも無い plan では `word/document.xml` 全体が同一。
  - P2: `w:sectPr` の無い base に `titlePage` だけ、`type` だけの plan → 従来どおり `UnsupportedInUnit /sections/0`。
  - P3: blank base に `titlePage: true` → `<w:titlePg` が出る（設定ありの経路は残っている）。
  - P1〜P3 は修正前の `doc.rs` でも緑で、挙動は変わっていない。
- 手元: `cargo test -p ooxml-docx-wasm --all-features` 緑（plan テスト 22 件 + プローブ 2 件）。clippy は CI に任せた。

## Findings
（新しい指摘なし）

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2。Minor・nit はすべて round 1 からの持ち越し）
