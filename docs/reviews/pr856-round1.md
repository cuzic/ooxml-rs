# PR #856 レビュー（Opus, round 1）

対象: loop-pg1 @ f1db125f40c8ca467d6482ff32f6a7c262f36cf4

## 結論（先に）
`set_cell_edge` は `border_cells` の結果から自セルの辺（`w.2 == edge`）だけを残す実装で、隣セルの対の辺は必ず逆向きなので取りこぼしも混入もない。書き込みは `set_border` と同じ `write_lines` を通るので、検証・子の順序・既存属性の保持・Err 時の無変更は既存経路と同じ。プローブと手書き変異 2 つで確かめ、Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと
- 結合セル: 横結合 (0,1)-(0,2) で `Bottom` を非アンカー (0,2) に指定すると (0,1)(0,2) の両方に `lnB`、(1,*) の `lnT` は付かない。`Right` を (0,1) に指定すると最後の列 (0,2) だけに `lnR`。縦結合 (2..4, 4) の (3,4) に `Top` を指定すると (2,4) だけに `lnT`。変わったセルはこれだけ（プローブで全セルを比較）。
- 子の順序と既存の内容: `marL` と `a:noFill` を持つ `a:tcPr` に Bottom→Left→Top→Bottom(上書き) の順で書くと、`<a:tcPr marL="91440"><a:lnL/><a:lnT/><a:lnB/><a:noFill/>` の順になる（スキーマ順で、属性と fill は残る）。
- 同じ線の再設定: 結合セルを含むケースで、パッケージ全体がバイト単位で同一。
- Err ⇒ byte-identical: 範囲外と不正な線は、テストで `unchanged(&src)` と比較している。`check_line` と範囲検査は `edit` より前にある。
- 仕様の変異: (a) フィルタを外して隣も書く → `tables.rs:408`（cell 0 の `lnR` が 2 回目の呼び出しの noFill で上書きされる）で落ちる。(b) 結合範囲のアンカーだけに書く（`.take(1)`）→ `tables.rs:420`（row 4 に `lnR` が無い）で落ちる。
- 手元: `cargo test -p ooxml-pptx --all-features --test tables` 28 件通過、`cargo clippy -p ooxml-pptx --all-targets --all-features -D warnings` 通過。CI はレビュー時点で Rust ジョブが pending。
- 干渉: `write/table.rs` と ADR-0013 に触る open PR はほかに無い。

## Findings
### m1（Minor）: PR 本文に、仕様が求める「変異ごとに落ちるテスト」と、手元で回したもの/CI に任せたものの区別が無い
- 根拠: docs/tasks/pg1.md の受け入れ条件「List in the PR body which test fails for each」、AGENTS.md の PR 本文の規則。
- 修正案: 上の「仕様の変異」の 2 行と、手元/CI の区別を PR 本文に足す。

### m2（Minor）: テストが横結合（gridSpan/hMerge）の辺を通していない
- 根拠: 新しいテストの結合ケースは縦結合 (3,0) rowSpan=2 だけ。横結合での挙動はプローブで正しいことを確かめたが、`Edge::Top/Bottom` の結合経路を壊す変異はこのテストでは落ちない（`set_border` 側のテストに依存）。
- 修正案: (0,2) の `Bottom` で (0,1)(0,2) に `lnB` が付き (1,1)(1,2) が変わらないことを 1 つ足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
