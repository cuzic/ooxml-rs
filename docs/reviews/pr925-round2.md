# PR #925 レビュー（Opus, round 2）

対象: fix/xlsx-907-inverted-range @ e18edf048a919b792cd1e84d61059f080e6f1ec7（差分 727accf2..e18edf04）

## 結論（先に）
M1 は直った。`accept_move` の先頭で `MoveSpec::check_range` を呼ぶので、shadow を読むどの処理
（`cells_in_range`、`style_sensitive`、`target_snapshots`、`formula_echo_texts`、`edited_*_tags`）より先に拒否する。
`append_inner` で `accept_move` より前にある分岐（`StyleIndex` の変換、`is_sheet_noop`、`tab_color_noop`）は move には触れない。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。round 1 のプローブ（B1:B8 に値、Journal `move_range(B6:B2, 0, 3)`）は `InvalidArgument` を返し、保存結果は入力とバイト同一。
  Journal 側の検査を消す変異で `an_inverted_range_is_refused_and_changes_nothing` が `worksheet.rs:813` の panic で落ちる
  （fixture には 2〜6 行目があり、`B6:B2` などで `cells_in_range` の経路に届く）。プローブも同じく落ちる。
- m1: #926 で別に扱う（この PR の範囲外）。
- m2: 解消。前置き op が空の `refused` を足したので、`a == base` を直接確かめている。

## 実行したもの
head: `-p ooxml-xlsx --test move_range_refusals`（16 pass）、プローブ（pass）、`-p ooxml-xlsx-oracles move_range`（15 pass）。
変異（Journal の検査を削除）: oracle テストとプローブが落ちる。

## Findings
なし。PR 本文の記述は Journal 側の検査に合わせて直してある。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
