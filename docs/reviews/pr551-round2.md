# PR #551 レビュー（Opus, round 2）

対象: perf/xlsx-chartsheet-rebuild @ 7a468900f7883c5ef7d1c455b82e05aa58a8d88b（差分 f5872197..7a468900）

## 結論（先に）
M1 は直った。`add_chart_sheet` は `change.removed_shared_refs != 0`（`strip_cells` が数えた `t="s"`）のときだけ文字列 registry を落とし、
それ以外は残す。`strip_cells` の判定（`t.trim() == "s"`）は `scan_sheet` の数え方（`normalized_value` の `trim() == "s"`）と同じで、
ほかの値の型・ほかの機構では registry が数えるものは変わらない。round-1 のプローブは全位置・全 policy で一致した。
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）。

## 前ラウンドの解消状況
- M1: 解消。round-1 と同じ形の base（3D 式の `t="s"` キャッシュ 2 つ）で pos 0〜3、`StripDependentCaches` は registry を落とし、
  次の 2 回の文字列書き込みの bytes = add 後を開き直して同じ書き込み。`KeepStaleCaches`・`Deferred` は残し、`lookup_dump` が fresh
  `SharedStrings::activate` と一致、bytes も一致。
- m1（既存、add での `sst/@count` 未更新）: follow-up として PR 本文と ADR note に記録。受け入れる。
- m2: 解消。タイトルは「keeps the string and style registries across its rebuild」、ADR note (b) に no-strip 条件。

## 確認したこと（プローブはコミットしていない）
- 値の型のマトリクス（Sheet1・Sheet2 の `A2` が `INDEX(Sheet2:Sheet3!A1,1)`、キャッシュの型を変える × policy 3 種 × pos 0〜3、
  add 後に 2 回書き込み）: `t="s"`×2、`t="str"`×2、`t="inlineStr"`（`<is>`）×2、`t="str"` と `t=" s " s="0"` の混在、数値×2。
  全 60 通りで scan 一致・bytes 一致。`str`/`inlineStr`/数値の剥がしは `removed_shared_refs = 0` で registry を残すが、
  `scan_sheet` は `t="s"` しか数えず、`<is>` の中身や `str` の `<v>` は registry に入らないので正しい。空白付きの `t=" s "` も両者とも数える。
  rich text の共有文字列はセル側では同じ `t="s"` なので同じ経路。
- 剥がし以外の機構: add の staging は workbook part（`remap_local_names`・`remap_views`・`<sheet>` 挿入・`calcPr`）、`app.xml`、
  新しい chartsheet/drawing/chart part だけ。式のテキストは書き換えない（3D の範囲の変化は invalidate が扱う）。sst part は触らない
  （`add_sheet_part` は `stage_shared_string_count` を呼ばない）。chartsheet は `census_sheet_parts` に入らず、chart part は DrawingML の
  名前空間なので `scan_sheet` の対象外。`SharedStrings` は sheet 位置を持たない。
- styles: `strip_cells` は `remove_cell_value`・`remove_inline_string`・`remove_data_type` だけで `s` を消さない。chart の staging は
  styles part に触らない。`Registries` は `strings`/`styles` の 2 つだけで、`rebuild()` が registries を参照するのは既定値に戻す 1 箇所。
- 変異: `CHART_SHEET_KEEPS_STRIPPED_STRINGS` を立てると `!kept` の assert で落ちるうえ、bytes も pos 0〜3 すべてで不一致
  （assert を外しても bytes の比較で死ぬ）。意味のある変異。
- Rust の対象テスト（`a_chart_sheet_that_strips…`、`mutant_chart_sheet_restores…`、`chart_sheets_keep…`、`add_chart_sheet_keeps…`）は
  `--all-features` で通過。

## Findings

### n1（nit）: テストの説明が実際と少し違う
- 根拠: `strip_base` の doc は「`B1` … are 3D-reference formulas」だが式は `cell_mut(1, 0)` = `A2`。PR 本文の「scan equality of the
  kept registry in both policies」は、`StripDependentCaches` では registry を落とすので比較は `Deferred` だけで行われる（落とすことの
  assert と bytes の比較はある）。
- 修正案: doc を `A2` に直す。必要なら本文の表現を「kept registry (Deferred) equals a scan」にする。

## CI
レビュー時点で `test, clippy, codegen --check (Rust 1.99)` は pending、ほかのジョブは pass。マージ前に Rust ジョブの緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
