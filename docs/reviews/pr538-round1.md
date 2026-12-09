# PR #538 レビュー（Opus, round 1）

対象: fix/xlsx-536-dimension-link @ 94a5030bfc101931661eb4f79047e764895fd855

## 結論（先に）
ADR の読みは正しい。述語の緩め方は、changed set に入り、かつ Base と `RawCell` が違うセルだけを `may` に足すもので、
本物の `dimension` バグを隠さない（手書きの変異 4 つと既存の変異テスト 5 つが、すべて落ちる）。
ただし ADR は「広げる」と書いているのに、述語は「広げてもよい」としか言っていない。そのため #536 の 2 テストは、
そのセルで広げ忘れる変異を見逃す（m1）。別件として、`set_hyperlink` の `opts.text` が ADR-0014 §4 に反して
sst のある workbook でも inline string を書く（S1。この PR の修正対象ではない）。converged: yes。

## 前ラウンドの解消状況
round 1 なので無し。

## ADR の読み
- ADR-0024 §7.2 step 4: "each sheet's `dimension/@ref` (the Base's, as structural ops rewrote it) is grown to cover
  every cell of the changed set on that sheet, carried marks included (§4.4). … On a sheet with no changed cell and no
  structural op, the `dimension` element keeps its Base bytes."
- oracle 1 の `dimension` 行（Journal side）: "covers every surviving cell of its changed set **and**, without reference to
  the changed set, every surviving cell that a keyed or barrier op of the log targeted and whose value, type, resolved
  style, presence or formula-ness … differs from the Base cell …; on a sheet with no changed cell and no structural op,
  the `dimension` element has the Base's bytes"
- 旧述語は、P で違いが見えないとき（`differing.is_empty()`）に Base のバイトを要求していた。これは
  「changed cell の無いシート」の規則で、P では見えないが changed set に入っているセル（B1 の `t="s"` → `t="inlineStr"`）には
  当てはまらない。PR の読みは両方の文と合う。

## 条件「Base とバイトが違う」について
- `out.raw(c) != base.raw(c)` は `RawCell`（`s` `t` `cm` `vm` `has_f` `v` をパースした値）の比較で、バイト比較ではない。
  属性の順序や引用符（Layer 2 の綴り）の違いでは差にならない。
- 候補は `rec.changed` に限られる。changed set の外のセルは、バイトがどう違っても `may` に入らない。
  R2 で戻したセルや R1 で飛ばしたセルは Base の `RawCell` を持つので、これも入らない
  （`DimensionByTracked` / `SkipGrowsDimension` の既存テスト 5 つは、この PR の上でも落ちる）。
- 「changed set に入っている」だけを条件にしても ADR とは合う。バイトの条件はその部分集合で、上限を狭くするだけなので問題ない。

## 変異（`journal/commit.rs` の C5 呼び出し。`cargo test --release -- oracle1 dimension_may_grow` を既定件数で実行）
| 変異 | 結果 |
| --- | --- |
| 最大行 + 1 まで広げる | 12 以上のテストが落ちる（#536 の 2 テストは通る。B2 が範囲内にあるため） |
| 最大列 + 1 まで広げる | #536 の 2 テスト、strength テスト、生成テストを含む 12 以上が落ちる |
| 各シートで changed cell を 1 つ飛ばす | 12 以上のテストが落ちる。**#536 の 2 テストは通る** |
| 何も広げない | 12 以上のテストが落ちる。**#536 の 2 テストは通る**。strength テストは落ちるが、`rezip_replace` が `A1:B2` を見つけられないためで、述語が拒否したからではない |
| changed set の外のセルで広げる | 既存の `mutant_dimension_by_*`（3 つ）、`view::mutant_dimension_grown_by_a_restored_cell_is_killed`、`ledger::mutant_skip_grows_dimension_is_killed` が通る（どれも変異を検出する） |

上限はきつい。#536 の場合、`upper` は `A1:A2 ∪ B1 = A1:B2` なので、`A1:C2` も `A1:B3` も拒否される。

## Findings

### m1（Minor）: P で見えない changed cell による拡大を、ADR は必須としているのに、述語は「してもよい」としか言っていない
- 根拠: §7.2 step 4 は "is grown to cover every cell of the changed set" と書く。`p_dimension` はそのセルを `carries.may` に
  入れるので、上の「飛ばす」と「何も広げない」の変異で、`dimension_after_hyperlink_barrier_536{,_reopen}` が通る。
  プローブとして `carries.may.extend` を `carries.must.extend` に替え、oracle 1 を既定件数で回した。落ちたのは #537 の
  `fullCalcOnLoad` の失敗（PR head でも同じ seed で再現する。既知）だけで、`dimension` の失敗は無かった。
- 修正案: `must` に入れる（`out.raw(c).is_some()` のセルに限る）。または、strength テストに「`A1:A2` のままの出力を拒否する」
  assert を足す。

### S1（別件。この PR は対象外。ADR-0014 の規則違反）: `set_hyperlink` の `opts.text` は、sst がある workbook でも inline string を書く
- 根拠: ADR-0014 §4（revision 3, R2-2）は "That is the same write as `set_string` … a shared string through ADR-0006's
  registry when the workbook has a `sharedStrings.xml`, else an inline string" と書く。`LinkOptions::text` の doc comment も
  "the same write as `set_string`" と書く。ところが `hyperlink.rs:228` は `CellOp::Text`（inline）を作り、
  `plan_string_write` を通らない。#536 の B1（Base は `t="s"`）が `inlineStr` に書き換わるのは、このため。
  逐次側と Journal 側は同じコードを通るので、oracle 1 では差が出ない。
- 修正案: 別の Issue にする。`opts.text` を `plan_string_write` 経由にし、ADR-0014 §2 の `sharedStrings.xml` T2-append の行と
  合わせてテストする。直ったあとは、#536 の状況（同じ文字列を書き戻すと `t="s"` のまま）がたいてい消える。ただし m1 の規則は残す。

## CI・実行
- 手元（release）: `oracle1` と `dimension_may_grow` で 40 passed / 6 ignored（既定件数）。
- CI: `test, clippy, codegen --check` はレビュー時点で pending。そのほかはすべて pass。マージ前に緑であることを確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0。別件 S1 は Issue にする）
