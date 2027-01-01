# PR #986 レビュー（Opus, round 2）

対象: fix/pptx-977-merged-cell-borders @ 5e528fb5b0c47f4e76b52d15968fa6da9c3ff9b9

## 結論（先に）
M1 は直った。辺からはみ出す隣の範囲は対にせず、辺に収まる隣（同じ長さ・短い）は今までどおり origin に書く。
短い隣は辺の一部だけを覆うが、隣の範囲は辺に沿って帯を敷き詰めるので、全部が収まれば対の線の和は辺全体になる。
辺の一部だけが対になるのは、はみ出す隣を飛ばしたときだけで、その部分の扱いが note に書かれていない（Minor）。
`cargo test -p ooxml-pptx --all-features` は手元で全件（36 バイナリ）通過。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`border_cells` は隣の範囲が辺の範囲（Left/Right は行、Top/Bottom は列）に収まるときだけ対を書く。
  新ケース `long right`（(3,2) Right → (2,3) rowSpan=3 に書かない）と `long top`（(3,1) Top → (2,1) gridSpan=2 に書かない）、
  `same length`（(1,1) Right → (1,3) に書く）で確かめている。判定式（`n.r0 >= m.r0 && n.r0 + n.nr <= m.r0 + m.nr`、列も同様）は正しい。
- m1: 解消。note は gridSpan の右辺、rowSpan の下辺、2-D の右辺と下辺を挙げている。

## 確かめたこと
- 短い隣（依頼 1）: 例えば (2,3) rowSpan=3 の Left では (2,1)（行 2、gridSpan の origin）と (3,2)、(4,2) に書く
  （既存ケース `v left`）。各々が辺の一部を覆い、和が行 2〜4 の全体になる。辺の外に線は出ない。
  §3「共有辺は食い違わない」は、辺に収まる隣だけで成り立つ。
- 既存期待値の変更（依頼 2）: `v border`（(2,3) rowSpan=3 の Bottom）から (5,3) `lnT` を外した。
  (5,3) は gridSpan=2 で列 3〜4 を覆い、辺（列 3 のみ）からはみ出す。round 1 の期待は M1 そのもの（列 4 まで線が出る）だったので、外すのが正しい。
  ほかの既存テスト（`borders_write_both_sides_of_a_shared_edge` など）の隣は結合なしで、影響しない。
- `examples/manual_check.rs` 24 番（merge(3,1)-(4,2) に Left/Bottom）: 隣の (3,0) rowSpan=2 は行 3〜4、(5,1) gridSpan=2 は列 1〜2 で、
  どちらも辺に収まるので対が書かれる。観察項目は成り立つ。
- 新しい拒否は無い。wasm は `set_cell_edge_full` だけを使い、この変更の影響を受けない。
- 新しい Blocker / Major は見つからない（依頼 3）。

## Findings
### m1（Minor）: はみ出す隣を飛ばすと、辺の中のその部分で共有辺が食い違うことが note に無い
- 根拠: 辺に沿った隣のうち、はみ出す範囲だけを飛ばす。例えば列 1〜3 にわたる範囲の Bottom の下に、(x,1) が結合なし、
  (x,2)-(x,4) が gridSpan=3 のとき、対は (x,1) にだけ書かれ、列 2〜3 では隣の線（元のまま）とこちらの線が食い違う。
  どちらの書き方でも §3 を全体では満たせない形で、飛ばすのは妥当だが、note は「辺の外で §3 が崩れるのを避ける」とだけ書いている。
  この混在の形（一方は収まり、一方ははみ出す）のテストも無い。
- 修正案: note に「はみ出す隣と重なる部分では、共有辺は食い違ったまま残る」と 1 文足し、混在の形を 1 ケース足す。follow-up でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
