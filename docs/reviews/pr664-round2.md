# PR #664 レビュー（Opus, round 2）

対象: fix/xlsx-copy-c7 @ 6a43264301fa881fe0f49939255606e5db7a4622

## 結論（先に）
round 1 の M1・m1・m2 はすべて直っている。`no_base` はシートごとに sort してから `binary_search` で引いており、並び順は debug ビルドの `debug_assert!(is_sorted)` で守られている。oracle 11 の緩め（`noise_copied`）の取り消しは、#659 前の byte 一致の条件（`spanning == 0 && strict`）に正しく戻っている。#660 の不具合を戻す変異は、oracle 11 の生成ケースで殺された。main の取り込みは衝突なしで、新しい不具合は見つからなかった。
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）。

## 前ラウンドの解消状況
- M1（C7 が二乗）: 解消。`c7_no_base` は sheet ごとの `Vec` を `sort_unstable` し（`journal/commit.rs`）、`canonicalize_cells` は `binary_search` で引く（`canonical.rs`）。PR 本文の計測（10 万セル、各 4 回。負荷平均 6.0〜7.7）は、`no_base` が空のビルドと誤差の範囲で同じ。round 1 の 6.15〜8.74 s の増加は消えている。
- m1（table rename の後のセルの主張）: 解消。PR 本文と ADR-0031 の note を直し、固定ケース `tables::a_session_cell_after_a_table_rename_is_canonicalized` を足した。下の変異 1 で落ちる。
- m2（`base_s: Some` が no_base に入らないテスト）: 解消。`copy::a_carried_base_cell_keeps_its_base_s0_and_order` は、carried で `base_s.is_some()` であることを確かめたうえで、`t="b" s="0"` の順と `s="0"` が残ることを確かめる。PR 本文によれば、round 1 の変異 B を殺す。

## 検証

### 1. 並び順の前提（M1）
- `carried` は `BTreeMap<CellKey, Carry>` で、`CellKey` は `(SheetId, RowId, ColId)` の順に並ぶ。行や列を挿入すると、新しい id は位置の順に並ばない。そのため、`cell_index` で位置に直した `CellIndex` は、sort しないと位置の順にならない。sort は必要である。
- sort の鍵（`CellIndex` の derive した `Ord`、row → col）と `binary_search` の鍵は同じ。分け方は `cell_index` の sheet index で、`c7_cells` と同じ関数から出ている。そのため、C7 の呼び出し側（`commit.rs` の `no_base.get(&sheet)`）で sheet がずれることはない。
- 同じ位置に 2 つの key が来ることはない（位置は一意）。重複があっても `binary_search` の結果は変わらない。
- 他の呼び出し側は、`canonical.rs` のテストで空のスライスを渡す 2 か所だけ。

### 2. 収束した SHA（53f4b57a）以降のコミット
- `92e67e84`: round 1 のレビューファイルだけ。
- `28e45bce`（M1 m1 m2）: 上のとおり。ライブラリの変更は sort、`binary_search`、`debug_assert` の 3 行だけ。
- `ef5a5727`（main の取り込み、#659）: `git show --remerge-diff` は空で、手で解いた衝突は無い。取り込まれた差は #659 そのもの（`history/across.rs`、`tests/{mod,predicates,tables}.rs`、ADR-0031、`pr659-round1.md`）。
- `6a432643`（oracle 11 の緩めの取り消し）: 下の 3。

### 3. oracle 11 の緩めの取り消し
- `noise_copied` と `source_noise` を関わるところごと消し、byte 一致の条件を `lo.spanning == 0 && strict` に戻した。これは #659 の前（`91879434^1`）の `across.rs` の条件と文字どおり同じである。#659 から HEAD までの `across.rs` の差は、この取り消しの 23 行だけ。
- そのため、noise の後のコピーも、ほかのケースと同じく byte 一致で判定される。ADR-0031 の note も、「Open question」から「#660 で直り、oracle 11 は byte 一致に戻った」に直っている。
- 検出力は変異 1 で確かめた。#660 の不具合そのもの（`c7_no_base` を空にする）を、決定的な 600 件（`across_structural_ops_reaches_every_kind`）と proptest（`history_independence_across_structural_ops`）がどちらも殺した。#659 の緩めがあったら、この 2 つは通っていたはずの変異である。
- 範囲外の観察: noise の後のコピーが byte 一致で判定された件数を数える下限は無い。今回の変異では生成器がその形に届いていることが分かったが、将来の生成器の変更で届かなくなっても気づかない。必要なら follow-up で、`Counts` にこの件数と下限を足す（指摘にはしない）。

### 4. 手書き変異（コミットしていない。`cargo test -p ooxml-xlsx --all-features --lib`、debug）
| 変異 | 範囲 | 結果 |
| --- | --- | --- |
| 1: `c7_no_base` が常に空の map を返す（#660 の前の挙動） | `journal::tests::{history::across,copy,tables}` | **殺された**（4 件: `copy::a_copys_inherited_cells_are_canonicalized_as_the_sources`、`tables::a_session_cell_after_a_table_rename_is_canonicalized`、`across_structural_ops_reaches_every_kind`、`history_independence_across_structural_ops`） |
| 2a: sort と `debug_assert` の両方を消す | `journal::tests::{history::across,copy,tables}`、`canonical::` | 生き残った（100 passed） |
| 2b: sort だけを消す（`debug_assert` は残す） | `journal::`、`canonical::` | **殺された**（oracle 11 の proptest で `canonical.rs:291` の `debug_assert` が発火） |

2a が生き残るのは、テストの範囲では、sort されていない `no_base` を `binary_search` しても、出力が変わるほどセルを取りこぼさなかったためである。並び順を守っているのは `debug_assert` だけだが、テストはどれも debug で走るので、2b のとおり sort を消せば CI が落ちる。指摘にはしない。

## Findings
なし。

## 他の open PR との干渉
open な PR は #497（docx）と #196（docx の ADR）だけで、触るファイルは重ならない。

## CI（読んだだけ）
@ 6a432643 の時点で、`test, clippy, codegen --check (Rust 1.99)` は実行中だった。それ以外の 12 件はすべて成功していた。マージの前に、この 1 件が緑であることを確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
