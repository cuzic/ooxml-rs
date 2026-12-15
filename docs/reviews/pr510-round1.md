# PR #510 レビュー（Opus, round 1）

対象: fix/xlsx-oracle1-dimension-red @ a58d0dc04b5315645eba8f287959c68fc8aae505

## 結論（先に）
oracle 1 の `dimension` 述語は緩んでいない。#508 の carry 境界（must ⊆ 出力 ⊆ must ∪ may）は、carry のあるシートでも過大・過小の両方を落とす。
モデルの修正は製品の `new_sheet_ids` と同じ数（1 + MAX_ROWS + MAX_COLS）を、同じ時点（受理後）で進める。製品コードの変更は無い。
converged: yes。

## 確認したこと
- 差分は `crates/ooxml-xlsx/src/journal/tests/` と `docs/reviews/` だけ。製品コードの変更は無い。
- モデルの修正は製品と一致する。`sheets.rs` の `new_sheet_ids` は `Add` と `AddChart` の両方（L166, L180）で、
  `Run::fresh(1)`、`Run::fresh(MAX_ROWS)`、`Run::fresh(MAX_COLS)` を引く（`reference::MAX_ROWS = 2^20`、`MAX_COLS = 2^14`）。
  引くのは `apply` が成功した後なので、拒否された add は counter を進めない。モデルの `apply_sheet` も、受理された op でだけ呼ばれる（`tests/mod.rs:614`）。
  `FRESH = 2^21` の u32 は、およそ 4,000 回の add まで溢れない。
- モデル側の変異（手書き。コミットしていない）:
  - 加算を外す、+1 ずらす、-1 ずらす: どれも `rename_structural_link` と `add_sheet_insert_rows_link` が落ちる。
- Journal 側の `dimension` 変異（手書き。コミットしていない）:
  - `grown_dimension` で各セルの 1 列右まで広げる（過大）: 固定ケース 2 件が落ちる（`A1:C2 is outside carry bounds A1:B2 through A1:B2`）。
    lib 全体では 29 件が落ちる（history、view、oracle_strength、structural を含む）。
  - `grown_dimension` で最後のセルを飛ばす（過小）: 固定ケースと、生成ケースの oracle 1 が落ちる。
  - carry だけのセル（`changed_by_sheet` の carried ループ）に絞った変異:
    - 1 列右まで広げる: `oracle1_with_chart_sheets` が既定の件数で落ちる。
    - 最初の 1 セルを飛ばす: `oracle1_with_chart_sheets` と `moves::generated_sheet_moves_preserve_oracle1` が既定の件数で落ちる。
- `may` の境界は上限だけを広げる。`may` に入るのは、epoch の生の木は違うが P では同じセルだけ。
  過大な `dimension` が通るのは、その位置にちょうど `may` のセルがあるときだけである。
  carry の無いシートは、これまでどおり木の完全一致で比べる。
- 既定の件数での実行（release、all features）: oracle 1 の 29 件（keyed、structural、chart sheets、固定ケース）が通った。lib 全体も 947 passed、0 failed。

## Findings
### m1（Minor）: #507 が同じ根本原因を、位置の解決で回避している
- 根拠: #507（AddSheet → 列挿入 → AddTable）は、changed key を現在位置から model id に引き直す。
  この PR で、追加シートの後の fresh id は両側で一致する。そのため #507 の引き直しは不要になり、id のずれを隠しうる。
- 修正案: この PR のマージ後に、#507 の固定ケースが #507 なしで通るかを確かめる。通るなら、#507 を閉じるか縮める。

### n1（nit, 既存）: 差分のあるシートで、oracle 1 の生成ケースは `dimension` の過大を上から押さえない
- 根拠: 全セル 1 列右まで広げる変異は、1 回目の実行で生成ケースの oracle 1 をすべて通った（固定ケースだけが落とした）。
  `p_dimension` の差分のあるシートの節は、覆っているか（下限）しか見ないためである。#474 より前からある穴で、この PR が作ったものではない。
  history、view、oracle_strength が同じ変異を落とす。
- 修正案: 後続で、Journal 側の上限を「Base（構造操作後）∪ changed set の位置」にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
