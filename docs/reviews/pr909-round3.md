# PR #909 レビュー（Opus, round 3）

対象: impl/adr0041-move-openpyxl @ 79e1f31ea6b72c088a57679dbc97f943e9bf0ad6

## 結論（先に）
M2・M3・m4 は直った。`_rect_minus` は 4 片の一般形になり、`_current_row` は「`_touched` に覆われていない列を持つ最後の行」まで
しか上げない（`_new_cells_last_row`）。openpyxl 3.1.5 を相手にした移動・`append`・touch の乱択列は、upstream 内部の
`_current_row` まで含めて 1 件もずれなかった。`_touch` の変更は `move_range` を使わない限り元の挙動と同じ。
残るのは、遠くへ移動した後の touch が 2 乗の時間になる性能の Minor 1 件だけ。converged: yes。

## 前ラウンドの解消状況
- M2: 解消。round 2 のプローブ 3 つ（`one` `two` `three`）が pytest に入り upstream と一致。`_rect_minus` の上・下の片を捨てる変異はどちらも落ちる。
- M3: 解消。プローブ 2 つ（`four` `five`）が一致。`_touch` と `move_range` の両方で `_new_cells_last_row` を使い、`_touch` 側を `r2` に戻す変異も落ちる。
- m4: 解消。`six`（右の片）と乱択テストで覆われる。
- n3: この PR の外（下の follow-up にまとめた）。

## 確認したこと
- `maturin develop --release` の上で `tests -m "not fault_injection"`: 623 passed, 3 skipped。ハーネス `--check`: pass=110, known=62, unsupported=1, fail=0。
- 手書き変異（すべて `test_openpyxl_compat_mr.py` で落ちた）: `_rect_minus` の上の片・下の片を捨てる、`_touch` の `top` を常に `r2`、
  `_new_cells_last_row` が常に最下行を返す、列の隙間判定の `break` を消す、`active` の上端による絞り込みを消す。
- openpyxl 3.1.5 との乱択比較（スクラッチのスクリプト。コミットしない）。毎手 `(min_row, max_row, min_column, max_column, dimensions)` と、
  upstream の `_current_row` と本実装の `_current_row` を比べ、最後に `append` の行を比べた:
  - touch・代入・`iter_rows`・`ws["A1:C3"]`・`append`・`move_range` の 15 手 × 3,000 列: 不一致 0（`_current_row` を含む）。
  - 同じ手を読み込んだブック（保存済みのセル 1〜6 個）で 2,000 列: 不一致 0。
  - `insert_rows`/`delete_rows`/`insert_cols`/`delete_cols` を混ぜると不一致が出るが、調べた例はすべて構造操作そのものの既存の差
    （移動を含まない列で再現する。下の follow-up）。移動が差を作った例は見つからなかった。
- `_touch` の変更が `move_range` なしの挙動を変えないこと: 新しい分岐は `_tx` の最下行が `_current_row` より下のときだけ動く。
  移動以外の経路では、touch・`append` が `_current_row` を上げ、行の挿入・削除が `_current_row` を範囲の最下行に取り直し、
  列の挿入・削除は行を変えないので、この状態にならない。既存の pytest（上の 623 件）とハーネスも変わらず通る。
- 乱択テストは CI で回る: `Python binding` ジョブ（ubuntu・windows、Python 3.10）は `.venv-rel` に `openpyxl==3.1.5` を入れて
  `pytest tests -m "not fault_injection"` を実行する。テストに skip の仕掛けは無い（openpyxl が無ければ skip ではなく失敗する）。
  79e1f31e の ubuntu ジョブは緑（windows は確認時点で実行中）。手元の所要は 0.2 秒。

## Findings

### m5（Minor）: 遠くへ移動した後、上の行を順に touch すると `_touch` が毎行 `_touched` 全体を走査する（2 乗）
- 根拠: `ws["A1"] = 1; ws.move_range("A1", rows=5000)` の後に 5,000 行 × 10 列を `ws.cell(r, c).value` で読むと 5.7 秒
  （移動なしは 0.3 秒）。`_touched` は touch のたびに伸びるので、新しい行ごとの `_new_cells_last_row` が O(n) になる。結果は正しい。
- 修正案（follow-up）: `_current_row` より下にある矩形だけを別に持ち（`_current_row` が上がったら捨てる）、それだけを走査する。

## Follow-up（この PR の外。main 2ffb4435 の `_core.py` に差し替えて同じ結果を確かめた。known-differences には無い）
- `ws["B9"] = 1; ws.insert_rows(1, 2)` の後の `min_row` が upstream 3（`A3:B11`）、本実装 11（`B11:B11`）。
- `ws["A6:C9"]; ws.delete_rows(1, 3)` の後の `min_row` が upstream 1、本実装 3（round 2 の n3）。
- `ws["A5"] = 1; ws.cell(7, 5).value; ws.append([1, 1]); ws.delete_cols(5, 3); ws.delete_cols(1, 3); ws["B3"] = 1` の後の
  `dimensions` が upstream `B3:B3`、本実装 `B3:B8`。
- 空のシートで `ws.insert_rows(3, 2)` の後の `_current_row` が upstream 1、本実装 0（次の `append` の行が変わる）。
- 構造操作の後、upstream が持つセルの集合（`_cells`）と本実装の `_touched` がずれ、その後の `move_range` や touch の結果も
  ずれることがある。構造操作の差を直すときに、上の乱択比較に構造操作を混ぜて確かめるとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
