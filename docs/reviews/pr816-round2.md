# PR #816 レビュー（Opus, round 2）

対象: test/xlsx-792-flag-waiver @ 2cb39389cbf81e89ae9e35ee5b72c0d557f31e8c

## 結論（先に）
round 1 の M1 と m1 はどちらも直っている。`p_calc_chain` は main とまったく同じ数え方（両辺ともコピー抜き）に戻り、
`chain_changed` の変異は main の oracle と同じ 13 件に、新しい固定テスト 3 件を足した 16 件で落ちる。
`p_cache` の両辺はコピー込みで揃っていて、Base 対 Base の waive も、出力側の数え違いによる誤検出も起きない。
新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1（`p_calc_chain` の緩み）: 解消。`formula_set()` = `formula_cells(false)` = `cells_in(false)` で、main の `all_cells()`（= `cells_in(false)`）と同一。
  `formula_set()` の利用は `p_calc_chain`（`predicates.rs:1215`）と新テストの比較だけ。`formula_cells(true)` は `p_cache` の 2 か所（`:1382` `:1385`）だけ。
- m1（`cache/flag` を製品から切り離して固定するテストが無い）: 解消。`the_flag_clause_is_judged_on_a_copy` が、コピー先 `A1` の `<v>` を手で消した出力に
  `check_side_with` が `[cache/flag] … unwritten strip true` を返すことを、コピー後のコピー元への書き込みあり・なしの両方で固定している。

## Findings
なし。

## 確かめたこと
- **`p_cache` の両辺の数え方**: `live_base` は `base.formula_cells(true)` を出力側に位置のあるものに絞った集合、比較相手は `out.formula_cells(true)`。
  `virtual_sheets` を持つのは `Doc::with_copies` で作った Base だけ（呼び出しは `Pair::base_doc` と `history/across.rs` の Base 側のみ）で、出力 Doc では
  `formula_cells(true)` と `formula_cells(false)` が同じ集合になる。よって実際の判定での比較相手は main の `out.formula_set()` と変わらない。
  Base 対 Base（`check_docs` の waive 判定）では両辺が同じ関数・同じ `pos` で数えられ、`with_copies` が `back` にコピーの id を入れるので絞り込みでも落ちず、等しくなる（waive されない）。
- **`chain_changed` の変異（`copy_sheet.rs` の `let chain_changed = false && shadow…`）**: 対象 3 モジュールで、
  - この PR の oracle: 16 件落ちる。
  - main の oracle（`predicates.rs`・`mod.rs`・`copy.rs` を origin/main に戻す）: 13 件落ちる。
  - 差は新テスト 3 件だけで、共通のテストの落ち方は完全に一致（`round_1_b1_…`、`two_copies_…`、`table_renames_around_a_copy`、`history::across` 2 件、`full_calc_after_a_copy` 4 件など）。
- **新テストの変異（PR の変異表の再確認）**:
  - `formula_set()` を `formula_cells(true)` に戻す（round 1 の緩み）: `a_calc_chain_kept_after_a_copy_of_formulas_is_caught` と `a_base_with_copied_formulas_waives_no_clause` が落ちる。
  - `p_cache` の `live_base` を `formula_cells(false)` にする（#792 の waive が戻る）: `the_flag_clause_is_judged_on_a_copy` と `a_base_with_copied_formulas_waives_no_clause` が落ちる。
  - どちらも PR 本文の表どおり。3 本ともそれぞれ別の変異で落ちる。
- **`Doc::calc_chain` の `pub(crate)`**: `Doc` は `journal/tests/predicates.rs` にあり、`journal/mod.rs:39` の `#[cfg(test)] mod tests;` の中なので、
  テスト以外のビルドには現れない。同じ構造体のほかのフィールドも `pub(crate)` を使っていて、可視性の漏れは無い。
- **他の open PR**: #815 が `journal/tests/mod.rs` に触るが、round 1 のとおり hunk は重ならない。

## 手元で回したもの
- `cargo test -p ooxml-xlsx --all-features --lib -- journal::tests::copy journal::tests::history journal::tests::oracle1::full_calc`（83 passed）
- 上の変異 3 種（`chain_changed` は PR と main の oracle の両方で）。変異とプローブはコミットしていない。
- CI はレビュー時点で実行中（判定は CI の緑を前提とする）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
