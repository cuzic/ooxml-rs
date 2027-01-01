# PR #949 レビュー（Opus, round 1）

対象: fix/openpyxl-928-read-after-move @ 6bf8032e75c0a6a0162b5aa762bc3ff06094ef02

## 結論（先に）
converged: yes。`Cell.value` の miss で 16 セルの行ストリップを prefetch しても、観測できる状態は main（1 セルずつ読む）と
同じだった。値・例外・`_touched`/`_high`/`_tx`/`_current_row`/`_rich`・`max_row`/`max_column`/`dimensions`・`append` の行・
`iter_rows` の結果を、書き込み・リッチテキスト・マージ・構造操作・シート操作・保存と再読込と交互に比べた。
キャッシュは書き込みごとの pop と構造操作・マージでの全消去で既に無効化されており、ストリップが新しい経路を開いていない。
Minor 1 件、nit 2 件。

## 前ラウンドの解消状況
初回。

## 確認したこと
- 3 者差分プローブ（スクラッチ、コミットしない）: 同じ操作列を「PR（`_STRIP=16`）」「main 相当（`_STRIP=1`。
  `_prefetch(r,c,r,c)` は main の 1 セル読みと同じ）」「openpyxl 3.1.5」に流す。操作は `ws.cell(r,c).value` の読み
  （単セル、行の 24 セル、列 16384 付近）、書き込み（数値・文字列・式・None）、隣のセルへの書き込みと読み直し、
  `number_format` の変更と読み直し、`CellRichText` の代入、`append`、`move_range`、行列の挿入削除、`merge_cells`/`unmerge_cells`、
  `iter_rows`、`create_sheet`+`remove`、保存と `load_workbook(rich_text=True/False)`。各ステップで値と例外、上の内部状態を比べ、
  最後に upstream が持つ全セルを両方で読んで比べた。600 seed × 25 ステップで **PR と main は全ステップ一致**。
  upstream との差は main でも同じ既知の差（重なるマージの拒否、マージ済みセルへの書き込みの例外型など）だけ。
- プローブの検出力: `Cell._set` の `ws._cache.pop((r, c), None)` を消す変異を入れると、seed 17 で「読んだセルの隣に書いて
  読み直す」手順が PR 側だけ古い値（`None`、正しくは `45000.5`）を返して落ちた（戻し済み）。
- 列 16384 付近: `c + 15 > 16384` のストリップは native が範囲外で拒否し、1 セル読みに戻る。値は main と同じ。
  範囲外の座標（行 0、列 0、行 1048577、列 16385）を `_read` に直接渡すと、例外の型と文言は 1 セル読みと同じ。
- ファイル由来のマージで隠れた値（B1:C1 で C1 に値）: A1 を読んで C1 がストリップに入っても、`unmerge_cells` 後の C1 は main と同じ
  （native は隠れた値をそのまま返すので、キャッシュの有無で値が変わらない。upstream の `None` との差は main からの既知の差）。
- 手元: `maturin develop --release`（heavy.sh）後、`tests/test_openpyxl_compat_mr.py` 16 passed。

## Findings
### m1（Minor）: コミットされたランダム差分テストが、読んだ値を比べていない
- 根拠: `test_random_moves_and_appends_match_upstream` の `touch` は `ws.cell(r, c).value` を読むが、結果を捨てている。
  この PR が変えたのは読み値のキャッシュなので、古い値を返す回帰（上の変異）はこのテストでは落ちない。
  新しいテスト `test_cell_reads_after_far_move_use_strips_not_single_cells` は呼び出し回数を見るだけ。
- 修正案: `touch` の読みの値を両側で比べ、「読む → 隣（同じ行で右に 1〜15 列）に書く → 読み直す」の手順を 1 種類足す。
  上の変異（`_set` の pop を消す）で落ちることを確かめる。

### n1（nit）: 列 16369 以降のストリップは毎回範囲外で失敗してから 1 セル読みに戻る
- 根拠: `_read` は `c + _STRIP - 1` を切り詰めないので、右端付近の miss は native 呼び出しが 2 回になる。値は正しい。
- 修正案: `min(c + _STRIP - 1, 16384)` にする。

### n2（nit）: 1 セル読みに戻ったときの例外に、ストリップの例外が暗黙の `__context__` として付く
- 根拠: 1 セル読みを `except` 節の中で呼ぶため、そこで例外が出ると traceback に「During handling of the above exception」
  としてストリップ側の例外も出る（型と文言は同じ）。
- 修正案: `except` 節では印だけ付け、1 セル読みは節の外で行う。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
