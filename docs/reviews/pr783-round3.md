# PR #783 レビュー（Opus, round 3）

対象: fix/xlsx-778-fullcalc @ 4d93368802c50866b077d5636b71f80fd353c66a

## 結論（先に）
round 2 の M1（コピー元に数式→コピー→コピー元を値に戻すと Journal が立てない）と n1 は直った。
ただし、継承マークの `base_formula` を「コピー元の基準」にしたことで、逆の向きの穴ができた。Base で数式のコピー元セルを、
セッションがコピー前に数式でなくし、コピー後にコピー元とコピー先の両方へ数式を書く。すると Journal は calcChain を残し、
`fullCalcOnLoad` も立てない（逐次はどちらも行う）。calcChain を残すのは oracle 1 の `calcChain` 節の違反で、round 2 のコードでも main でも起きない（M1）。
converged: no。

## 前ラウンドの解消状況
- M1（数式→コピー→コピー元を値に戻すと Journal が立てない）: 解消。`a_formula_copied_then_taken_off_the_source` は
  round 2 の `copy.rs`（039306d7）に戻すと `Number(3.0)` で `(true, false)` になって落ち、PR のコードでは通る（再確認した）。
- m1（コピーのあるケースで oracle 1 が `cache/flag` を waive する）: 別 Issue #792 に回された。この PR では扱わない。
- n1（ADR note の「still」）: 解消。「now … (on main the Journal missed it)」になった。

## 確かめたこと
- **表駆動のプローブ**（oracle 1 の `drive(..).finish_live()`、Fx::Oracle("A1:C5")、`(逐次, Journal)` の `fullCalcOnLoad`。
  コミットしない。シート位置 2 と 3 を指せるように `Where`/`SGen` を手元だけで広げた）。
  コピー元は Sheet2 で、末尾（位置 2）に "Cp" としてコピーする。対象セルは `A1`（Base で数式）と `B1`（Base で空）。
  - コピー前のコピー元への書き込み: 数式 / 数値 / `ClearValue` / `RemoveFormula` / スタイルのみ / なし
  - コピー後のコピー元とコピー先への書き込み: 数式 / 数値 / `ClearValue` / `RemoveFormula` / なし（それぞれ。両方あるときは順序 2 通り）
  - その後の操作: なし / Cp の行 1 削除 / Cp の対象列削除 / コピー元の対象列削除 / コピー元の列 A 挿入 / Cp の名前変更 /
    Cp の `delete_sheet` / Cp のコピー（Cq） / Cq の後で Cp に数値 / Cq に数式 / Cq に Clear の後で Cp に行挿入
  - 計 5,412 ケース。結果は `(false,false)` 1,385、`(true,true)` 3,793、`(true,false)` 222、oracle の panic 12、`(false,true)` 0。
- `(true, false)` の内訳:
  - `B1`、コピー前に数式、コピー後にコピー元とコピー先をどちらも数式でなくす（180 件）: 出力の数式セルの集合は Base と同じ。
    正味（R3）の判定で、`a_round_trip_on_the_copy` と同じ種類。許容する。
  - `A1`、コピー前に数式でなくし（数値 / Clear / RemoveFormula）、コピー後にコピー元とコピー先の両方に数式を書く（42 件 + panic 12 件）。下の M1。
- round 1 M1 の 2 手（`a_formula_then_a_copy`、`a_style_a_copy_then_a_formula_on_the_copy`）は `(false, false)` のまま。
- **ADR / コメントの文面**: ADR-0031 §6.2 の括弧書き、#778 の post-acceptance note、`copy.rs` の `CopyInputs::marks` と `copy_inputs` のコメントは
  「コピー元の基準の formula-ness（carried の `base_formula`、無ければ tracked の `base_p`）」でそろっていて、コードと合う。
  ただし note の「the Journal flags only when a write on the source or on the copy changed a cell's formula-ness」は、
  下の M1 の入力では成り立たない（M1 の修正と一緒に直す）。
- **他の open PR**: `journal/{copy,structural,commit,sheets}.rs` と ADR-0031 に触る open PR は、#783 のほかにない。

## Findings

### M1（Major）: Base で数式のコピー元を、コピー前に数式でなくし、コピー後にコピー元とコピー先へ数式を書くと、Journal は calcChain を残し `fullCalcOnLoad` も立てない（oracle 1 の calcChain 節違反、round 2 / main からの退行）
- 根拠: 次の 4 手（PR のコード）。
  `Content(Where::Sheet2(0, 0), Lit::Number(3.0))`（Base で `Sheet1!A1+1` の `Sheet2!A1`）、
  `SheetOp(SheetG { kind: 8, which: 127, name: 2 })`（Sheet2 を "Cp" として末尾へ）、`Sheet2!A1 = Formula("1+1")`、`Cp!A1 = Formula("1+1")`。
  - `finish_live` が `mod.rs:1191` で `Journal side: [calcChain] calcChain: kept although the formula-cell set changed` で panic する。
    Journal の出力は calcChain あり・`fullCalcOnLoad` なし。逐次の出力は calcChain なし・フラグあり。
    3 手目を `ClearValue` / `RemoveFormula` にしても、後ろの 2 手の順序を入れ替えても、Cp の名前変更を足しても同じ。
    後ろに Cp の行や列の削除、`delete_sheet`、コピー元の列の挿入削除、Cp のコピーを足すと、calcChain は消えるがフラグは `(true, false)` のまま。
  - round 2 の `copy.rs`（039306d7）では同じ 4 手が `seq chain=false flag=true | journal chain=false flag=true`。main の `base_formula = false` でも立つ。
  - 理由: コピーの記録（`removes_calc_chain`）は**コピー時点**のコピー元で決まる。このときコピー元に数式がないので、calcChain は残す。
    一方、継承マークの `base_formula` は**基準**（数式）で決まる。そのため `Cp!A1` に後で書いた数式は「変化なし」と判定される。
    基準とコピー時点の間でコピー元の formula-ness が変わると、コピー先の数式はどちらの判定にもかからない。
    出力では、calcChain に無い数式セル `Cp!A1`（キャッシュなし）ができる。
    oracle 1 の `calcChain` 節は waive されない。生成器がこの並びを引けば、#778 と同じく main の CI がシード次第で落ちる。
- 修正案: `copy_inputs` で、内容マークのあるコピー元セルについて、コピー時点の formula-ness（round 2 の `state_of`/`p_content` の式）と基準の formula-ness を比べる。
  違えば、コピーの成功後（`sheets.rs` の `copy_marks` の直後）に、sticky な formula-set 変化として `self.dead_fx_changed |= …` を立てる。
  `CopyInputs` に bool を 1 つ足し、`copy_inputs` 自体は状態を変えない（Err ⇒ 無変更を保つ）。
  コピー時点と基準が違うのは、セッションの書き込みがコピー元の formula-ness を変えたときだけで、逐次側はその書き込みですでに
  フラグを立て、calcChain を落としている。だから Journal ⊆ 逐次は保たれる。
  手元でこの形（`copy.rs` +6 行、`sheets.rs` +1 行）を試した。上の表のうち、コピー前の書き込みが数式・数値・なしの 3 行（2,706 ケース）で、
  panic と `(true, false)` は 0 件になった（`B1` の往復の 180 件も `(true, true)` になる。許される向き）。`(false, true)` は 0 件。
  `full_calc_after_a_copy` の 6 件、`journal::tests::{copy, sheets, structural, structural_calc}` もすべて通る（141 passed）。
  round 1 M1 の 2 手と `a_round_trip_on_the_copy` の `(true, false)` も変わらない。
  上の 4 手を `full_calc_after_a_copy` に `(true, true)` で固定し、Journal の出力に calcChain が無いことも assert する。
  ADR note には、コピー時点と基準が食い違ったセルが sticky な変化になることを 1 文足す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
