# PR #986 レビュー（Opus, round 1）

対象: fix/pptx-977-merged-cell-borders @ 2442ec7f1ea9185fbb69b3e020b7acc7e8091134

## 結論（先に）
自分の結合範囲の辺を origin に寄せる変更（横・縦・両方向・表の端）は正しく、`table_test2.pptx` の保存形と一致する。
ただし `set_border` の対の罫線で、**隣の結合範囲がこちらの辺より長い**場合、結合していない 1 セルへの呼び出しが
隣の origin の辺全体（範囲の長さぶん）に線を書く。これまでの出力では、描かれる線は頼んだ 1 セル分だけだった。
テストも ADR の note もこのケースを扱っていないので Major とする。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと
- `cargo test -p ooxml-pptx --all-features --test tables`: 31 passed（手元、heavy.sh）。
- プローブ（コミットしない。`table_test2.pptx` に `set_border`、変わった `a:tc` を列挙）:
  - `set_border(4, 0, Bottom)`（(3,0) rowSpan=2 の隠れセル）→ (3,0) `lnB` と (5,0) `lnT` だけ。正しい。
  - `set_border(3, 0, Left)`（表の左端）→ (3,0) `lnL` だけ。対は書かない。正しい。
  - `set_border(3, 1, Top)`（上が (2,1) gridSpan=2）→ (3,1) `lnT` と (2,1) `lnB`。M1 と同じ形（下記）。
  - `set_border(3, 2, Right)`（右が (2,3) rowSpan=3 の隠れセル (3,3)）→ (3,2) `lnR` と **(2,3) `lnL`**。M1。
- `write_lines` は変わらず、`a:lnL/R/T/B` の順序は lens が決める。スキーマ上の新しい形は無い。
- Err ⇒ byte-identical: 新しい拒否は無い（`check_line` と `CellNotFound` は `border_cells`/`origin` より前）。
  テストは結合セルでの拒否も入力と同一であることを確かめており、それで足りる。
- 局所性: 新テストは期待セル以外の全 `a:tc` を入力と比べ、隠れセルに線が無いことも見ている。
- 呼び出し元: `ooxml-pptx-wasm`（`deck.rs:747`）は `set_cell_edge_full` だけを使い、出力は変わらない。
  bindings に pptx の罫線 API は無い。`examples/manual_check.rs` の 24 番（merge(3,1)-(4,2) に Left/Bottom）は
  新規則で (3,1) `lnL`・(3,0) `lnR`・(3,1) `lnB`・(5,1) `lnT` になり、観察項目（隣と同じ線、二重や欠けなし）は成り立つ。
  `examples/table_cases.rs` は (0,0) の結合なしの辺で、変わらない。
- 既存テストの期待値の修正: 結合範囲の部分だけを新規則に直し、`set_cell_edge_writes_one_side_only` は
  局所性の比較を「origin 以外の全セル」に広げている（以前より強い）。ごまかしではない。
- ハーネスの XMLSyntaxError: main の CI（run 53137861235、PptxGenJS ジョブ）にも同じ
  `dump.py failed on upstream case_defect_2` のトレースバックが出ている。upstream（PptxGenJS）側の既知の壊れたケースで、
  wasm は変更された関数を呼ばないので、この PR は原因ではない。
- 他の open PR に `write/table.rs`・`tests/tables.rs`・ADR-0013 を触るものは無い。

## Findings
### M1（Major）: 隣の結合範囲がこちらの辺より長いと、頼んでいない長さまで線を書く
- 根拠: `border_cells`（`write/table.rs` の `for (rr, cc) in across { let (r0, c0) = g.origin(rr, cc); … }`）は、
  隣のセルが結合範囲に入っていれば、範囲の大きさに関係なくその origin に対の辺を書く。
  `table_test2.pptx` で `set_border(3, 2, Edge::Right, …)`（(3,2) は結合なしの 1 セル）とすると、
  (3,2) `lnR` に加えて (2,3)（rowSpan=3、行 2〜4）に `lnL` が書かれる。origin の `lnL` は範囲の左辺全体なので、
  行 2 と行 4 にも線がかかり、その向かいの (2,1)（(2,2) の origin）と (4,2) の `lnR` とは食い違う
  （ADR-0013 §3 の「共有辺は食い違わない」が、頼んだ辺の外で新たに崩れる）。
  main ではこの呼び出しは (3,3)（隠れセル）の `lnL` に書いていて、PowerPoint はそれを読まないので、
  描かれる線は (3,2) の行 3 だけだった。つまり #977 の対象（自分の範囲が結合）ではないケースで、見た目が広がる方向に変わる。
  fixture の根拠は、隣の範囲が辺の内側に収まる場合（(1,1)↔(1,3) は同じ高さ、(1,3) の下の (2,3)/(2,4) は各 1 列）だけで、
  長い隣の例は無い。新テストの 6 ケースもすべて「隣が辺に収まる」形で、ADR-0013 の note にもこの挙動は書かれていない
  （PR 本文の「判断したこと」にだけある）。
- 修正案: 隣の範囲が辺の外へはみ出すとき（`Left/Right` なら隣の行範囲が `m.r0..m.r0+m.nr` に収まらない、
  `Top/Bottom` なら列範囲が収まらない）は、その隣の origin には書かない（対の辺を諦め、描画を頼んだ長さに留める）。
  owner が「origin に書いて広げる」を選ぶなら、それを ADR-0013 の note に出力の変化として書く。
  どちらでも、`set_border(3, 2, Right)` と `set_border(3, 1, Top)` をテストに加える。

### m1（Minor）: ADR-0013 の note が、これまで描かれなかった辺を gridSpan の右辺だけと書いている
- 根拠: main の `border_cells` は `Bottom` で最後の行（rowSpan なら隠れセル）にだけ、2-D 範囲の `Right` は
  最後の列（全行が隠れセル）にだけ書いていた。rowSpan の下辺と 2-D の右辺・下辺も、これまで描かれなかった。
- 修正案: 「gridSpan の右辺、rowSpan の下辺、2-D 範囲の右辺と下辺」と書く。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
