# PR #922 レビュー（Opus, round 1）

対象: fix/openpyxl-915-insdel-touched @ 8cf2cbb31e7882d82d93717cf6461174696ebe72

## 結論（先に）
`_structural` が upstream 3.1.5 の `_move_cells`（`iter_rows(min_row=idx)` / `iter_cols(min_col=idx)` で
`idx`（delete は `idx+amount`）から max_row/max_column までの全セルを作ってから動かす）と
`insert_rows`/`delete_rows` の `_current_row` 設定を正しく写している。拡張した差分ファズ
（新規・読み込み済みブック、値の比較込み、stale 行を無効化した状態で 22 万ステップ）で不一致は 0。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
初回。

## 確認したこと
- upstream との対応: `_gutter` の範囲、`delete_rows` 後の `_current_row = max_row`（セルが無ければ 0）、
  `insert_rows` 後の `max_row`（空シートでは 1、`idx == 1` なら A1 が作られて `1+amount`）、
  `insert_cols`/`delete_cols` の補充セル作成で `_add_cell` が `_current_row` を上げる点（`_touch` が
  `_new_cells_last_row` で同じ扱い）。帯の行・列は「完全に上書きされる」か「gutter で消える」かのどちらかで、
  `_axis_delete` で帯を落とすモデルと一致する。`ext0` を native 操作の前に取っているのも正しい。
- 独自の差分ファズ（PR のテストに `values`（`ws.values` の比較。`_current_row == 0` の分岐も通る）、
  `cell.value = None`、幅広の `at`（1..15）と `amount`（1..8）、複数セルの append、`load_workbook`
  から始める系列を追加）:
  - stale 行のスキップあり: 6,000 試行で不一致 0。
  - **スキップの過大さの確認**: `_extent` の native 部分を `used_range(..., "values")` に差し替えて
    （＝ #915 再現 3 の Rust 修正後を模擬）スキップを外した: 新規ブック 9,000 試行・18 万ステップ、
    読み込みブック 4,000 試行・8 万ステップで不一致 0。スキップが層の別の不一致を隠していない。
- 手書き変異（すべて `test_random_moves_and_appends_match_upstream` で落ちる）: delete の補充開始行を
  `at` にする、`ext0` を native 操作の後で取る、列方向の補充を外す、行方向の補充を外す、
  空シートの insert 後 `_current_row` を 0 にする。
- `@_guarded` とクラスの間に定義の挿入なし（Cell / Worksheet / Workbook とも main と同じ）。
  Python 3.10 で使えない構文なし。
- 手元: maturin develop --release、`pytest tests -m "not fault_injection" -k "openpyxl or compat"`:
  312 passed, 1 xfailed（strict xfail は再現 3 で期待どおり落ちる）。
- 同じファイルに触る open PR なし。

## Findings
### m1（Minor）: スキップされる試行の割合が PR 本文の「~1%」より多い
- 根拠: `_stale_edge_row` を数えると 400 試行中 55 試行（約 14%）が途中で打ち切られる
  （ステップ単位では 5,770 回中 55 回、約 1%）。打ち切った試行は残りのステップと最後の append 比較を失う。
  上の差し替えプローブで、隠れている不一致は無いことは確認済み。
- 修正案: PR 本文と Rust 側の Issue に「試行の約 14%、ステップの約 1%」と書く。Rust の修正後に
  スキップを外すことを、その Issue の受け入れ条件に入れる。

### n1（nit）: `_stale_edge_row` は A..AZ だけを読む
- 根拠: insert_cols を重ねると列が AZ を超えうる。その場合、値が AZ より右にしかない行を stale と誤判定して
  試行を打ち切る（安全側。カバレッジが減るだけ）。
- 修正案: 読む範囲を stored extent の列範囲にする（`range_boundaries(rng)` の c1..c2）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
