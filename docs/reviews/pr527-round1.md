# PR #527 レビュー（Opus, round 1）

対象: fix/xlsx-predrop-cell-value @ e2605cec5832e9a89969b16681460145c47e4ce2

## 結論（先に）
事前 drop の数値・bool・error の枝が、`State::Value::v`（名前空間を見ない最初の `v`）ではなく `CellView::cell_value()`（`read_range` と同じ SpreadsheetML の `<v>`）を読むようになった。`<v>` が無いときは `""` を比べるので、数値は `parse_f64("")` が `None` で drop しない、bool は `parse_bool("")` が `None`、error は空と一致しないので、どれも適用側に倒れる。R1（`journal/state.rs` の `state_of`/`child`）は差分に無い。converged: yes。

## 確認したこと
- 差分は `worksheet.rs` の事前 drop の 3 枝とコメント、`tests/range_writes.rs` だけ。
- 新しいテスト 3 件（名前空間付きの `v` が先にあるセルへの数値・bool・error の書き込みが適用される）は、作者の報告では旧コードで落ちる。m2 の `t=' e'` のセルは error の枝を無効にすると落ちる。
- error の比較は `<v>` の生のテキストとの完全一致で、空白付きの綴りは適用側に倒れる（安全側）。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
