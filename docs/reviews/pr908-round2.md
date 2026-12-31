# PR #908 レビュー（Opus, round 2）

対象: perf/oracle-memory @ da0756f56905587b622003b909d1188f21b3c6c6

## 結論（先に）
M1・m1・n1 はいずれも挙動で直った。新テスト 3 本は 4096 行を超える経路を通り、「shadow の行を集めない」変異と
「行番号を 0 始まりに直さない（`r - 1` → `r`）」変異の両方を値違いのテストが落とす。`row_numbers` の `Err` は
`rows > DENSE_ROWS` のときしか呼ばれないので、空シートや 2 枚目の無いブックでは出ない。新しい Blocker/Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`rows_past_the_dense_limit_*` 3 本を追加。shadow の行を集めない変異で
  `..._with_different_values_differ` が落ちた（2 passed / 1 failed）。片側だけのテストはこの変異でも通るが、
  round 1 で確認したとおり、後続行の item 番号のずれから `derived_at` の `located` の差として検出されるため。
  テストとしては期待どおりの挙動を固定している。
- m1: 解消。`cells().flatten()` を `row_numbers()` に替え、`Err` を `compare` の `Err` にした。
  `row_numbers` は `RowEntry.row`（1 始まり。`index.rs` のコメント）を返し、`r - 1` は正しい（off-by-one 変異も上のテストが落とす）。
  `row = 0` は index が `BadRowR` で sheet 単位の `Err` にするので、下位桁あふれは起きない。
- n1: 解消。`scan_rows` の doc コメントに settle の前提を書いた。

## m1 の `Err` が正常系で出ないか
- `scan_rows` は `rows > DENSE_ROWS` の枝でだけ `worksheet_by_index` と `row_numbers` を呼ぶ。空シートや
  2 枚目の無いブック（`dims` が `(0, 0)` のまま）はこの枝に入らない。
- 行だけあってセルの無い行は `row_numbers` に含まれ、走査する行が増えるだけ（`read_all` はその位置を両側で読むので同じ定数）。
- `Err` になるのは sheet 単位の index エラー（`row` の `r` 欠落・順序違反・`sheetData` の `mc:AlternateContent`）を持つ
  4096 行超のシートだけ。oracle の入力は生成した workbook で、そうした sheetData を作らない。
  以前の密な比較では、両側が同じ壊れ方なら `Ok` になった組が `Err` になるが、その入力は現れない。指摘にしない。

## Findings
なし。

## 確認したこと
- `cargo test -p ooxml-xlsx-oracles --all-features --lib journal::bisim::`: 17 passed（MemoryMax=6G、--test-threads=2）。
- CI: レビュー時点で Rust の test/clippy/codegen と libreoffice は pending、ほかは pass か skipping。マージは CI 全緑を待つこと。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
