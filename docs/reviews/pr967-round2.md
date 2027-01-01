# PR #967 レビュー（Opus, round 2）

対象: fix/journal-944-copy-dimension @ 758327f975d753ed953205a652231ad3a610b9c1（差分は 454c59ef から）

## 結論（先に）
M1 は直った。コピーで角を足すのは、このセッションの配列書き込みをコピーが継いだ anchor（`copy_arrays`）だけになり、
round 1 の再現は回帰テストとして入った。m1 も、コピー時点の source の範囲から上限を取る形で直った。
新しい指摘は Minor 3 つ（テストが主張を固定していない、上限の出どころが Journal 自身、`copy_inputs` の走査）。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- M1: 解消。round 1 のループ（`self.carried.keys()` を回す）に戻す変異で
  `a_move_rewriting_a_base_array_leaves_its_dimension_alone` と
  `a_copy_of_a_sheet_whose_base_array_a_move_rewrote_leaves_its_dimension_alone` が落ちる（手元で確認）。
  `the_copy_dimension_reaches_the_array_corner` は通る（角を足す側は残っている）。
- m1: 解消。structural シートのコピーを丸ごと外すのをやめ、上限を Base の範囲とコピー時点の source の範囲の和から
  始めている。

## `copy_arrays` の寿命（質問 1）
- save と replay で消し、replay は `accept` で copy を再実行するので作り直される。`truncate` は sheet op を切ると
  fast path に乗らず replay になる（`fast_plan`）。panic と poison も replay で戻る。途中で失敗した copy は
  `copy_marks` の後に失敗すれば replay で戻る。
- fast truncate が copy の後のセル op だけを切っても、キーは残ったまま commit が census を読み直すので、正しい。
- コピーの後に source へ書いても、`copy_arrays` のキーはコピーのシートのものなので影響しない。コピー上の anchor に
  後から書いた場合は、census に配列が無くなれば角は足されない。別の配列を書けば 1 つ目のループが扱う。
- save の後にコピーのコピーを取る場合: save で Base の `dimension` が角を含むので、コピーは範囲をテキストごと継ぐ。
  mark も `copy_arrays` も空で正しい。
- replay は全 log を置いたまま `accept` を回すので、`copy_inputs` の `written` 判定（`self.log.iter().any(..)`）は
  **コピーより後**の `ArrayFormula` も見る（m3）。コピー時点で source の anchor が Base 配列なら、その後そのキーに
  配列を書けないので、いまの API では届かない。プローブで確かめた: 書き込みは `ArrayAnchor`、移動は
  `MoveRefused(Array)` で拒否される。

## Findings

### m1（Minor）: `a_copy_of_a_moved_sheet_is_bounded_by_the_source_extent` は範囲の記録を固定していない
- 根拠: `p_dimension` の `copy_extents` の和を外す変異（`let base_ref = base_ref;`）で、このテストは**通る**。
  落ちるのは `a_copy_after_a_structural_op_keeps_the_upper_bound`（seed 463f1b04）。手元で確認した。
  コミットした seed 282a563b が、この変異で落ちるかは見ていない。
- 修正案: seed 282a563b の Case をそのままテストにする。または、テストを変異で落ちる形に直す。

### m2（Minor）: コピーの上限の出どころが Journal 自身
- 根拠: `Pair::step` は `self.j.dimension(source)` で source の範囲を取る。source が structural シートなら、
  source の上限は検査されない。そのため Journal の `dimension_cells` が広すぎても、source とコピーの両方で通る。
  逐次の copy は source の逐次の範囲をそのまま継ぐので、独立した基準は逐次側にある。
- 修正案: `self.seq` の source シートの `dimension` を、コピーの直前に読んで使う。

### m3（Minor）: `copy_inputs` の `written` 判定が、mark ごとに log 全体を走査する
- 根拠: `crates/ooxml-xlsx/src/journal/copy.rs` は mark ごとに `self.log.iter().any(..)` を回すので、
  O(mark 数 × log 長) になる。セルを 1 つずつ数万件書いてからコピーすると二乗で効く。また、上のとおり replay では
  コピーより後の entry も数える（いまは届かない）。
- 修正案: ループの前に、`seq` より前の `ArrayFormula` のキーを一度だけ `BTreeSet` に集める。速さの問題と、
  replay で後の entry を数える問題がまとめて消える。

## #968 について（質問 4）
#968 の内容（structural シートのコピーの上限を、コピー時点の source の範囲から取る）はこの PR で入った。
#968 は、このレビューの m2（基準を逐次側にする）に書き換えるか、m2 をこの PR で直すなら閉じてよい。

## CI
レビュー時点で `test, clippy, codegen --check` は pending（`changes` だけ pass）。マージ前に全緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
