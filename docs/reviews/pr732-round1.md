# PR #732 レビュー（Opus, round 1）

対象: fix/xlsx-journal-across-cache @ d8f550074a3f1c1a7942db6e6ac78f3d7cc5da1b

## 結論（先に）
「Journal の不具合ではなく、オラクルの見落とし」という結論は正しい。逐次 API でバリアを含めた同じ操作列を実行すると、
コピー先シートの `sheetData` は Journal の F・L の出力と一致した（`A5` の `<v>2</v>` も残る）。
probe が失敗して P だけになる頻度は低く（5,000 case 中 1 件）、検出力の低下は無視できる。
converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 検証
すべて一時的なテストで行い、コミットしていない。

1. **逐次 API との突き合わせ**: 固定テストの case（Thread fixture、`Copy(0)`、`B2` の `RemoveCommentThread`、
   `Sheet1` の列 A 削除）で、F の 3 つの操作をすべて `op::apply_seq` で `Workbook` に順に適用した。
   3 つとも `Ok` になった（スレッドを消してあるので列削除が通る）。結果を Journal の F・L の出力と比べた。
   - `sheet1.xml` と `sheet3.xml`（コピー）の `sheetData`: 逐次 == F == L。コピーの `A5` は
     `<f>1+1</f><v>2</v>` を保ち、`C1`/`C2` の式にはキャッシュが無い。
   - P の差は `xl/comments2.xml`（コピーのスレッド GUID）だけだった。逐次の実行で `StateGuids` を作り直したためで、
     セルの内容とは関係しない。
   - probe（`model::probe_doc`）は `ProbeOp::Struct` と `ProbeOp::Sheet` しか適用しない（`model.rs:41-57`）。
     バリアが無いので、`comments/grid.rs:373` の削除拒否（`threaded comment fallback`）で `None` を返す。
     PR の説明どおり。
2. **P だけになる頻度**: `TestRunner` で `acase_s()` を 5,000 case（ランダムなシード）回し、P-only の分岐で
   `probe_doc` が `None` になった件数を数えた。
   - P-only 1,661、うち copy を含むもの 380、述語を回したもの 1,250（copy の述語は 278）。
   - **probe の失敗で述語が外れたのは 1 件**（全 case の 0.02%、copy を含む P-only の 0.26%）。
   - 失敗した case は 0。
   この頻度なら、probe にバリアを再生させる作業（バリアの逐次版を probe に持たせる）に見合わない。Major にしない。
3. **`Pair::base_doc`（Open question）**: `oracle1::structural_case_s()` を 3,000 case 回し、`base_doc` の
   `None => base` を通った回数を数えた。**0 回**、失敗も 0 件だった。生成器には `Fx::Thread`、`BGen::Thread`
   （`RemoveCommentThread`）、copy、構造操作がそろっていて、理屈の上では届く。ただ、copy、スレッド削除、
   `B2` をまたぐ削除の順で引く確率がとても低い。届いたときに起きるのは #722 と同じ偽陽性（オラクルの失敗）で、
   不具合を見逃す方向ではない。**この PR で直す必要はない**。follow-up の Issue にする（m1）。
4. 変異: PR に書かれた変異（fallback を戻す）を固定テストが殺すことは、説明とコードから確認した
   （`(copies_ok, p_only, copy_predicates_checked) == (1, 1, 0)` の assert と、`cache/half1` の失敗文言）。
   再実行はしていない。
5. 干渉: open PR のうち `journal/tests/history/across.rs` と `journal/tests/mod.rs` に触れるのは #732 だけ。

## Findings
### m1（Minor）: `Pair::base_doc` に同じ黙った fallback が残る
- 根拠: `journal/tests/mod.rs` の `base_doc` が `probe_doc` の `None` を `base`（copy 無し）に置き換える。
  oracle 1 の生成器から理屈の上では届くが、3,000 case では 0 回だった。届けば #722 と同じ偽の失敗になる。
- 修正案: follow-up Issue にする。across と同じく、probe が失敗したら copy の述語を外して記録する。
  先に固定 case（Thread、copy、スレッド削除、列 A 削除）で再現してから直す。

### n1（nit）: P-only にしたときに外れる範囲が広い
- 根拠: `rec = None` にすると、copy のセルだけでなく、その case の述語がすべて外れる。頻度が低い（上記 2）ので
  実害はない。コメントの "held to P" はこの挙動をそのまま書いている。
- 修正案: 対応不要。頻度が上がったら、copy のセルだけを外す方式を検討する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
