# PR #787 レビュー（Opus, round 1）

対象: loop-dg4a @ d1125b18cf99a3a0a6592dbe84280f3361d47a7a

## 結論（先に）
`format_section` の本体は仕様どおり。sectPr の子はスキーマ順に入り、rsid・未知の子・`w:headerReference` は残る。
拒否は書き込み前に起き、局所性も保たれている。ただし、manual_check に足した `section-format.docx` が
`tools/lo-check/expected.json` に無く、PR CI の LibreOffice manual-check が manifest coverage で落ちる（M1）。
さらに PR は main と衝突していて（`crates/ooxml-schema/src/generated/wml.rs`）、CI がまだ 1 本も走っていない。
converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと（問題なし）
- 子要素の順序: 生成された `SectionProperties::CONTENT` の slot 順は headerReference/footerReference(≤6)、footnotePr、endnotePr、type、pgSz、pgMar、paperSrc … titlePg … の順。
  プローブで `w:footnotePr`/`w:pgNumType`/`w:docGrid` を持つ段落内 sectPr（`w:rsidR` 付き）に全フィールドを Set すると、
  `footnotePr, type, pgSz, pgMar, pgNumType, titlePg, docGrid` の順になり、`w:rsidR`/`w:linePitch` は残った。
  本文の最後の sectPr（`w:rsidSect`、`w:cols`）への `type` の追加も `cols` より前に入り、正しい。
- pgMar の符号: top/bottom は `i32`、left/right/header/footer/gutter は `u32` で、型が範囲を決める（仕様どおり）。`i32::MIN`/`u32::MAX` のテストあり。
- orient と w/h: 入れ替えない。`orientation: None` で `w:orient` を消し、`w:code` は残す（`section_format_preserves_extensions`）。
- no-op: `changed_twips` が既存の表記（`" 09000 "`、`"04294967295"`）を数値で比べて書かない。Planner の `push` も同じ値を落とす。
- 拒否（範囲外 `NoSuchSection`、末尾の sectPr が無い `NoSectionProperties`、表・content control 内の sectPr の `UnsupportedContext`、
  `w:sectPrChange` の `TrackedPropertyChange`、重複の `DuplicateProperty`（触らない `w:docGrid` も含む）、`NamespaceNotInScope`、gate）は
  すべて plan と dry run（`check_one`）の段階で、`pkg.apply` の前に起きる。各テストは `refused` の byte-identical 検査を通る。
- trackRevisions: `Operation::Structure` の gate（`TrackRevisionsOn`）で拒否される。仕様は sectPrChange の拒否だけを求めており、これに合っている。
- 局所性: `section_format_locality` が 1 節と 3 節の文書で、diff の範囲が対象の sectPr の中に収まることを確かめている。
- 手書き変異（どちらもテストで落ちた）:
  1. `changed_twips` の `old != Some(value)` を常に真にする → `section_format_twips_preserve_integer_spelling` が落ちる。
  2. 触らない singleton の重複検査（`max_each == Some(1)` のループ）を無効にする → `section_format_duplicate` が落ちる（`docGrid` の行）。

## Findings
### M1（Major）: 新しい manual_check ファイルが lo-check の manifest に無く、PR CI の LibreOffice manual-check が落ちる
- 根拠: `crates/ooxml-docx/examples/manual_check.rs:421` が `section-format.docx` を書く。`tools/lo-check/check.py:362` は
  バンドル内のファイルと `expected.json` のキーが一致することを `require` するので、`docx/section-format.docx` が無いと
  `manifest coverage: missing=['docx/section-format.docx']` で失敗する。`.github/workflows/libreoffice-check.yml` は `pull_request` で走る。
  名前も、ほかのファイルの番号付きの命名（`NN-…docx`）に合っていない。
- 修正案: main の `55-created-table` と PR #785 の `56-formatted-runs` に重ならない番号（例 `57-section-format.docx`）に改名し、
  `tools/lo-check/expected.json` に項目を足す（本文のテキストと、`word/document.xml` の `w:pgSz[@w:orient='landscape']`、`w:titlePg` などの xml 検査）。
  `tests/oracle/phase2_registries.py` の読み込み先も同じ名前に直す。

### m1（Minor）: title_page を変えても `Story::sections()` の `SectionUse.displayed` が古いまま
- 根拠: `displayed` は `Document::open` の `section_uses`（`document.rs:705-`）で 1 回だけ計算される。`format_section` で `w:titlePg` を
  付け外しすると、first ヘッダーの `displayed` が実際と食い違う。`insert_section_break` も節の番号をずらすのに再計算しないので、既存の振る舞いと同じ型の穴。
- 修正案: follow-up（dg5 のヘッダー・フッター作成で `section_uses` を再計算する所にまとめる）。この PR では直さなくてよい。

### m2（Minor）: PR 本文に手書き変異と「手元で回したもの／CI に任せたもの」の区別が無い
- 根拠: AGENTS.md の完了の定義とタスク仕様の共通節は、新しい検査ごとの変異と、それが落ちることを PR 本文に書くよう求めている。本文にはドライバの verify 結果しか無い。
- 修正案: 上の 2 つの変異（またはドライバ側で行った変異）を本文に書く。

## マージの前に必要なこと（指摘ではない）
- main と衝突している: `crates/ooxml-schema/src/generated/wml.rs`（`git merge-tree` で確認）。main を取り込み、生成物は
  `cargo xtask codegen` で作り直す。CI はまだ走っていない（`gh pr checks 787`: no checks）。
- 他の PR との干渉: #785 は `format.rs`・`lib.rs`・`structure.rs`・`tests/structure.rs` の末尾・ADR-0011 の末尾・`manual_check.rs`・
  `phase2_registries.py`・`expected.json` に触る。#786 は `format.rs`（`Kind`）・`lib.rs`・allowlist/report/`generated/wml.rs`・ADR-0011 の末尾に触る。
  後からマージする方は main を取り込み直し、生成物は再生成する。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
