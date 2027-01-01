# PR #952 レビュー（Opus, round 1）

対象: fix/xlsx-926-inverted-ranges @ 1f343cb95e6a73687983fbbb02b2a920903eeb90

## 結論（先に）
converged: yes。逆順の `CellRange` を受ける公開編集 API は、`copy_merge_style` を除いてすべて
変更前に `InvalidArgument` で拒否するか、既に拒否していた（`add_table`、`set_sparse_shared_formula_row`、`move_range`）。
Journal の `merge`/`unmerge`/`set_array_formula` は `resolve` とログ追記より前に拒否する。
`read_range`/`clear_range`/`cell_styles` の挙動変更はバインディングと wasm の呼び出し元に影響しない
（どの呼び出し元も `CellRange::parse` か正規化したタプルで範囲を作る）。Minor 1 件。

## 前ラウンドの解消状況
初回。

## 確認したこと
- 公開 API の洗い出し（`crates/ooxml-xlsx/src` で `CellRange` を引数に取る `pub fn` を grep）:
  - 新たに拒否: `unmerge_intersecting`、`reset_merge_follower_styles`、`remove_cell_hyperlinks`、`clear_static_array_row`、
    `set_shared_formula`、`set_shared_formula_master`、`plan_array_formula`（= `CellMut::set_array_formula*`）、
    Journal `merge`/`unmerge`（`barrier_range` の先頭）、Journal `set_array_formula`（`resolve` より前）。
  - 既に拒否: `add_table`（`check_table_range` の "reversed"）、`set_sparse_shared_formula_row`
    （`!range.contains(range.first)` か行の不一致）、`move_range`（両方、#907）。
  - 空を返す: `filled_cells`、`read_range`（3 つ）、`cell_styles`、`declared_rich_text`、`clear_range`（2 つ、ログもバイトも不変）。
    `RangeRead` は早期 return で `width` 0 のまま `assign`/`offset` を通らない。範囲外の角は `ordered` が先に検査するので、
    既存の「範囲外は Err」は保たれる（oracle `journal::read_range` の `invalid` は逆順かつ範囲外で、今も Err）。
- Journal `merge` は範囲を文字列で barrier に記録し、適用時に `CellRange::parse` が角を並べ直す。
  修正前は逆順の範囲が正規化された矩形として黙ってマージされていた。この PR の `barrier_range` での検査でそれが塞がる。
- 呼び出し元: Python バインディングの `RefArg::parse` はタプルを min/max で正規化し、文字列は `parse`。
  wasm（`crates/ooxml-xlsx-wasm/src/lib.rs`）の範囲はすべて `CellRange::parse`。`packages/` は wasm 経由。
  openpyxl 層は `read_range` に `((r1,c1),(r2,c2))` を渡すが、バインディングで正規化される。どれも挙動は変わらない。
- oracle の生成器: `journal/move_range.rs` と `oracle1.rs` の MoveRange は逆順を作りうるが、#907 から拒否済みで、この PR で変わらない。
- 手元（heavy.sh）: `-p ooxml-xlsx-oracles` を `read_range clear_range merge cell_styles move_range journal::public rich_declared`
  で絞って 75 passed、`-p ooxml-xlsx --test inverted_ranges --test range_writes` 3 + 54 passed。
- ADR-0039 の post-acceptance note と PR 本文に挙動変更が書かれている。

## Findings
### m1（Minor）: `Worksheet::copy_merge_style` が逆順の範囲で `Ok` の no-op になり、拒否しない
- 根拠: `crates/ooxml-xlsx/src/range.rs` `copy_merge_style` に `ensure_ordered` が無い。逆順だと `range.contains` が常に偽、
  `anchor.row..=range.last.row` が空になり、何も書かずに `Ok(())`。PR と ADR note の「編集 API は拒否する」という一覧から漏れている。
  バイトは変わらず、wasm からは `parse` 済みの範囲しか届かないので実害はない。
- 修正案: 先頭に `range.ensure_ordered("copy_merge_style")?;` を足し、`sequential_apis_refuse_inverted_range` に 1 行追加する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
