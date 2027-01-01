# PR #967 レビュー（Opus, round 1）

対象: fix/journal-944-copy-dimension @ 454c59ef256cda102ebc8b42f5e31170ea52ddbd

## 結論（先に）
#944 の修正（コピーの `dimension` が配列の角まで伸びる）は狙いどおり動くが、`dimension_cells` に足したループが
コピーに限らず **すべての carried content mark** を見るため、セッションが配列を書いていない Base の配列 anchor でも
`dimension` を角まで伸ばす。`move_range` が別シートの Base 配列 anchor の式を書き換えるだけで、Journal と逐次の
`<dimension>` が食い違う（main では一致）。converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## Findings

### M1（Major）: 新しいループが、セッションが書いていない Base 配列の角まで `dimension` を伸ばす（逐次は伸ばさない）
- 根拠: `crates/ooxml-xlsx/src/journal/commit.rs` の `dimension_cells` に足したループは、`carried` のうち
  `content_seq` を持つすべてのキーを見て、そこに census 上の配列があれば `result_range().last` を足す。
  `carried` に content mark が付くのはコピーだけではない。`move_range` は式を書き換えた Base セル
  （`journal/move_range.rs` の `untouched`）に `content_seq: Some(seq)` を付け、`close_epoch` も changed セルを
  carried に移す。逐次の `move_range`（`sheet_ops/grid/move_range.rs` の `corner`）は、移したセルと元の位置だけで
  `dimension` を伸ばし、書き換えた式のセルの配列の角では伸ばさない。
  再現（プローブ、コミットしていない）: `move_workbook()` の Sheet2 を
  `<dimension ref="A1:A2"/>…<c r="A1"><f t="array" ref="A1:C1">Sheet1!B2+1</f><v>11</v></c>…`
  （openpyxl が書く形: result セル B1:C1 が無く、`dimension` が anchor までしか無い）に置き換え、
  `mv(0, "B2:C3", 0, 3, false)` を 1 回。結果:
  - この PR: Sheet2 の Journal `A1:C2`、逐次 `A1:A2`。oracle 1 も
    `dimension: sheet 1: A1:C2 is outside carry bounds A1:A2 through A1:A2` で落ちる。
  - main の `commit.rs` に戻すと Journal `A1:A2` で一致し、テストは通る（この PR の回帰）。
  同じ Sheet2 をその後コピーすると、コピーの mark も同じ経路で伸びうる（copy_inputs が source の content mark を
  そのまま継ぐため）。
  生成器の fixture は result セルを持つ配列（または `dimension` が角を含む Base）しか作らないので、CI の oracle では
  出ない。
- 修正案: 角を足すのを「このセッションの配列書き込みがコピーに継がれた anchor」に限る。例えば `copy_inputs` で、
  source の mark のうち log の `ArrayFormula` のキー（または既にコピーで継いだ配列 anchor）に当たるものを覚えて
  Journal に持たせ（oracle 側の `copy_array_anchors` と同じ連鎖）、新しいループはその集合だけを回す。
  上の再現を回帰テストに加え、Base 配列 anchor が `move_range` で書き換わる場合（コピーあり・なし）に
  Journal と逐次の `dimension` が一致することを確かめる。

### m1（Minor）: structural シートのコピーの上限が丸ごと外れる
- 根拠: `journal/mod.rs` で、structural op が走ったシートのコピーを `struct_sheet_ids` に足し、`p_dimension` の上限
  （Base の範囲 ＋ changed set）を外している。source と同じ扱いで、seed 463f1b04 の偽陽性の説明も正しい
  （コピーの範囲は source の出力の範囲で、Base のものではない）。ただし代わりの上限が無いので、コピーの
  `dimension` を広げすぎる不具合はこのシートでは P（`dimension` を除外）でも述語でも捕まらない。
- 修正案（follow-up で可）: コピー直後の範囲を「コピー時点の source の出力の `dimension` ＋ その後の changed set」
  で上から押さえる。

## 質問への回答
1. 逐次より広げる場合: ある（M1）。コピーの配列書き込みの場合は、今回のテスト（3 配列 × 3 位置）と一致を確認。
2. 弱めた検査: `copy_array_anchors` を `array_anchors` に合流させたのは、コピーにも下限（角に届く）を課すので強化。
   structural シートのコピーの上限除外は m1（source と同じ扱いで、以前の検査は偽陽性だった）。
3. 手書きの変異: PR 本文の `if false && !ignores` で 5 テストが落ちる、という報告を採る（自分では回していない）。
   M1 の再現は、ループを広げすぎる方向の変異（= この PR 自体）を main のテストが捕まえない穴も示している。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
