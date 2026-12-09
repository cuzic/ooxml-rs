# PR #541 レビュー（Opus, round 1）

対象: fix/xlsx-540-hyperlink-sst @ 07a7f58659c3f5e98ff588f741cfd5a76843d8f0

## 結論（先に）
`set_hyperlink` の `opts.text` は `set_string` と同じ書き込み（`plan_string_write` → `edit_cell_ext`）になった。
プローブでは、sequential と Journal が同じ結果を出し、拒否は byte-identical だった。identity write、dependents の strip、
sst の count、R4 の圧縮も `set_string` と一致した。PR #538 の dimension の固定ケースは、移した後も述語の枝を通る。
Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
round 1 なので無い。issue #540（pr538-round1 S1）は解消した。sst があればテキストを共有文字列として書き、無ければ inline で書く。

## プローブ（コミットしていない）
- Journal の `Pair` を oracle_workbook に適用し、`finish`（P の一致、両側の述語）と `assert_replays` を見た:
  - B1（sst の "x"）に text "x": Journal は changed=0。dimension は Base の `A1:A2` のまま、B1 は無変更、sst の count は 3 のまま。
    sequential は `A1:B2` に広がる。`set_string("x")` で同じ操作をしたときと、両側とも同じ結果。
  - A1（数値。従属セルは C1、C2、Sheet2!A1）: 共有文字列 0 を再利用し、従属セルの `v` を strip、`fullCalcOnLoad` を立てる（`set_string` と同じ）。
  - C1（数式）: `f` を消し、`t="s"` にする。D1（rich の項目 2）に "abc": 項目を追加する（rich の書式は残らない。`set_string` と同じ）。
    A4（bool）に "m": 項目 1 を再利用し、count=4、uniqueCount=3。D2（inline の "il"）: 項目 3 を追加。
  - R4: A2 に text "fresh" を書き、そのあと `num(A2)` で上書き。Journal の保存では "fresh" が消え uniqueCount=3、
    sequential では残り uniqueCount=4。oracle を通る。
- 公開 API（`try_on` による byte-identical の確認）: `StringTooLong`、`MergedCell`（既存の項目、新しい項目）、`InvalidReference`、
  sst の `mc:AlternateContent` による拒否（PR のテスト）。どれも byte-identical。拒否のあとの書き込みは、新しく開いた
  ワークブックへの書き込みとバイト単位で同じ（activation は残らない）。
- 変異: `p_dimension` で `carries.must.extend(rec.changed …)` を消すと、移したテスト
  `dimension_may_grow_by_a_barrier_written_cell_p_cannot_tell_from_the_base` が落ちる（Journal side の `finish`）。
- oracle 1 と 12（`journal::tests::oracle1`、既定のケース数、release ではない）: 40 passed、3 ignored。

## #538 の固定ケース
移した後も、述語の枝を確かめている。D2 は inline の "il" から shared の "il" に変わる。P は同じでバイトは違い、
changed set に入って dimension が `A1:D2` に広がる。これは「P では Base と区別できないのに保存形式が変わったセル」で、
`p_dimension` の `out.raw(c) != base.raw(c)` の枝を通る（上の変異で落ちる）。
この枝は公開 op から今でも届く: このケース、keyed の `set_string` を inline セルに書く場合、`set_string_inline` を
shared セルに書く場合（旧ケースの逆向き）。枝は dead になっていない。

## Findings
### m1（Minor）: `set_hyperlink` の `forget_activation_on_error` を壊す変異が生き残る
- 根拠: hyperlink.rs の `set_hyperlink` から `forget_activation_on_error` の呼び出しを消しても、`journal::tests::barrier` と
  `tests/phase4_part2.rs` は全部通る。count がずれた sst（count="9"）で、拒否のあと数値を書いても出力の差は観測できなかった。
  挙動の穴ではなく、テストの穴。
- 修正案: 拒否（`MergedCell` など）のあとに `registries.strings.is_none()` か `string_activations` を確かめる単体テストを足す。
  `second_session.rs` と同じ形。

### n1（nit）: `plan_string_write` を 2 回呼んでいる
- 根拠: hyperlink.rs の `text_op`。1 回目の結果は `plan_cell_write` に渡し、2 回目の結果を適用に使う。registry の plan は純粋なので
  結果は同じ。読み手が迷うので、1 回目を clone して使うか、2 回呼ぶ理由をコメントに書く。

## その他
- PR #507 も `oracle_strength.rs` に触れている。どちらかを先に入れたら、もう一方は取り込みのときに衝突を確認する。
- CI（head 07a7f586）: test/clippy/codegen と Python（windows）は pending。ほかは緑。マージ前に全緑を確認する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
