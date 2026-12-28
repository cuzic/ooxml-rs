# PR #783 レビュー（Opus, round 4）

対象: fix/xlsx-778-fullcalc @ 9e0f8d3f01844006b520c6de83b0c32b2c84c393

## 結論（先に）
round 3 の M1（コピー前にコピー元を数式でなくし、コピー後にコピー元とコピー先へ数式を書くと Journal が calcChain を残し、フラグも立てない）は直った。
round 3 と同じ 5,412 ケースの総当たり表をこの head で回し、oracle の panic・`(true, false)`・`(false, true)` はすべて 0 件。
`fx_changed` は拒否されたコピーでは捨てられ、`copy_inputs` は読むだけ。ADR note もコードと合う。converged: yes。

## 前ラウンドの解消状況
- M1（round 3）: 解消。表のうち `A1`・コピー前に数値 / Clear / RemoveFormula・コピー後にコピー元とコピー先の両方へ数式（両順序、後続の操作 11 種すべて）は
  round 3 で `(true, false)` 42 件と panic 12 件だったが、すべて `(true, true)` になった。
  PR の `the_source_off_a_formula_at_the_copy_then_formulas_on_both` が 4 手を `(true, true, calcChain なし)` で固定している。

## 確かめたこと
- **総当たり表**（`full_calc_after_a_copy` に `#[ignore]` のプローブを手元だけで足した。コミットしない。`Pair::step`/`step_structural` と
  `finish_live`、Fx は `oracle_workbook("A1:C5")`、`(逐次, Journal)` の `fullCalcOnLoad`。各ケースを `catch_unwind` で数えた）。
  コピー元は Sheet2、末尾（位置 2）へ "Cp" としてコピー。セルは `A1`（Base で数式）と `B1`（Base で空）。
  - コピー前のコピー元への書き込み: 数式 / 数値 / `ClearValue` / `RemoveFormula` / スタイルのみ / なし
  - コピー後のコピー元とコピー先への書き込み: 数式 / 数値 / `ClearValue` / `RemoveFormula` / なし（両方あるときは順序 2 通り）
  - その後の操作: なし / Cp の行 1 削除 / Cp の対象列削除 / コピー元の対象列削除 / コピー元の列 A 挿入 / Cp の名前変更 /
    Cp の `delete_sheet` / Cp のコピー（Cq） / Cq の後で Cp に数値 / Cq の後で Cq に数式 / Cq の後で Cq に Clear、Cp に行挿入
  - 計 5,412 ケース（debug ビルドで約 37 分）。

  | | `(false,false)` | `(true,true)` | `(true,false)` | panic | `(false,true)` |
  | --- | --- | --- | --- | --- | --- |
  | round 3（4d933688） | 1,385 | 3,793 | 222 | 12 | 0 |
  | round 4（9e0f8d3f） | 1,385 | 4,027 | 0 | 0 | 0 |

  `(true, false)` があれば、セル操作を抜いた同じ手順の逐次出力と数式セルの集合を比べて、往復かどうかを分ける仕掛けも入れた。今回は該当なし。
  round 3 の `B1` 往復 180 件も `(true, true)` になった（許される向き）。
- **(2) sticky による余計なフラグ**: `(false, false)` は round 3 と同じ 1,385 件で、`(false, true)` は 0 件。
  動いたのは `(true, false)` と panic の 234 件だけで、どれも `(true, true)` へ移った。`fx_changed` が立つのは、セッションの書き込みが
  コピー元の formula-ness を基準から変えたときだけで、そのとき逐次側はその書き込みでフラグを立てている。表もそれと合う。
  round 1 の M1 の 2 手（`a_formula_then_a_copy`、`a_style_a_copy_then_a_formula_on_the_copy`）も表に含まれ、`(false, false)` のまま。
- **(3) `Err ⇒ byte-identical`**: `copy_inputs` は `sheets.rs:170` で適用前に呼ばれ、足された分は `snapshot_cell`・`state_of`・`p_content` の読み取りだけ
  （`structural.rs:300–305` の `formula_changed_among` と同じ形）。`dead_fx_changed |= inputs.fx_changed` は `sheets.rs:341` で、
  `applied` が `Err` のときの早期 return（`sheets.rs:222–228`）より後ろにある。拒否されたコピーでは `inputs` ごと捨てられ、フラグは変わらない。
  `state_of` の `shared_text` から来る新しい `Err` 経路は、sst の rels か XML が壊れているときだけで、同じ読み取りは `formula_changed_among` にもある。
- **(4) ADR note**: ADR-0031 の #778 note に足された文（コピーの記録はコピー時点で決まる、コピー時点の formula-ness が基準と違う内容マークのセルは
  sticky な変化、`dead_fx_changed` はコピーの成功後に立つ）は、`copy.rs` の `CopyInputs::fx_changed` と `copy_inputs`、`sheets.rs` の 1 行と合う。
  「against its base or as the copy saw it, which the sequential side flags too (at that write)」も上の (2) の理由と合う。
- **CI**: この head で全ジョブ緑（Rust の test/clippy/codegen を含む）。
- **他の open PR**: `journal/{copy,sheets,state}.rs` と ADR-0031 に触る open PR は #783 のほかにない。

## (5) 表のプローブを PR に残すか（意見）
全体（5,412 ケース）は debug で約 37 分かかり、`#[ignore]` でも回されなくなるので、そのまま残す価値は低い。
守りは #792（コピーを含むケースで oracle 1 が `cache/flag` 節を waive しない）を直すのが本筋で、それまでは PR がすでに固定した
3 つの小さなテスト（round 2 M1、round 3 M1、`other_writes_before_the_copy_never_drop_the_flag`）で足りる。
残すなら、後続の操作を「なし / Cp の `delete_sheet` / Cq」の 3 種に絞り、`(true, false)` の往復判定込みで #792 から参照する形がよい（約 1,500 ケース）。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
