# PR #909 レビュー（Opus, round 1）

対象: impl/adr0041-move-openpyxl @ 3511410c54e9ce9a782cae1ea8fbcced970e1b8f

## 結論（先に）
native 呼び出し・エラー写像・StaleCell/DV 切り離し・prefetch 全消去・Err ⇒ byte-identical は ADR-0041 § 4/§ 5 どおりに動き、
ハーネスは手元でも pass=109, known=60, fail=0（スコアボードと一致）。ただし層の「touched 記録」と `_current_row` を
`move_range` が更新しないため、移動後の `append` が upstream と別の行に書き、`max_row`/`dimensions` もずれる（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- `test_openpyxl_compat_mr.py` / `_c1.py` / `test_errors.py`: 115 passed。ハーネス `--check`: fail=0、c114–c119 と u20 の結果はスコアボードどおり。
- Test oracle 2 の各ケース（重なり c114、hyperlink+note c115、translate と絶対参照 c116、他シート式と名前 c117、上書きによる `#REF!` c118、upstream が受ける拒否 c119）は揃っている。
- 当日ノートの `PartNotEditable` 拒否は、同じ組み立ての双子ワークブックとの比較で byte-identical（`to_bytes` はコミットするので、拒否の前には呼べない）。
- 手書き変異: `_sgen` を進めない → 落ちる。`rows <= 0 and cols <= 0` → `rows <= 0` → **生き残る**（m2）。`self._rich.clear()` を `finally` に入れる（拒否でも消す） → **生き残る**（m3）。
- 他の open PR（#497, #196）とファイルの重なりは無い。

## Findings

### M1（Major）: `move_range` が touched 記録と `_current_row` を更新しないので、`append` の行と `max_row`/`min_row`/`dimensions` が upstream とずれる
- 根拠: ADR-0039 § 5 の `max_row`… 行は「structural edits shift and drop them like cells」「`append` uses `_current_row` … raised by every touched coordinate」と定める。
  upstream の `move_range` は `S` の全セルを `_get_cell` で作り（`_add_cell` が `_current_row` を `S` の最終行まで上げる）、`D` に置き、`S \ D` を消す。
  `_structural` は `_touched`/`_tx`/`_current_row` を直すが、`move_range`（`_core.py` L843–867）は何もしない。プローブ:
  ```python
  ws['A1']=1; ws['A6']=6; ws.move_range('A5:B9', rows=1, cols=1); ws.append(['x'])
  # openpyxl 3.1.5:   dimensions A1:C10, max_row 10, max_column 3, 'x' at A10
  # ooxml_rs.openpyxl: dimensions A1:B7,  max_row 7,  max_column 2, 'x' at A7
  ws['A1']=1; ws.move_range('A1', rows=5)        # upstream min_row 6, 'A6:A6' / ours 1, 'A1:A6'
  ws['B1']=1; ws['A1'].value; ws.move_range('A1', rows=9)   # upstream max_row 10 / ours 1
  ```
  `Ok` のまま、`append` が別の行にデータを書く。known-differences にも無く、ハーネスの c114 は `S` が既存の格子の内側なので出ない。
- 修正案: 成功時に `_current_row = max(_current_row, S の最終行)`、`_touched := (_touched \ S) ∪ {D}`（矩形の差は最大 4 つ）、`_tx` を再計算する。
  拒否時は何もしない。own case（移動後の `append` と `dimensions`、`S` が格子の外へはみ出す移動）と pytest を足す。

### m1（Minor）: 「当日追加したノートは動かせない」は実際より狭い記述。前回の保存以降に足したノートがシートのどこかにあると、そのシートの移動はすべて拒否される
- 根拠: `ws["Z9"].comment = Comment(...)`; `ws["A1"] = 1`; `ws.move_range("A1", rows=2)` → `RefusedError` `("xlsx", "PartNotEditable")`（ノートに触れない移動でも）。
  一方 `wb.save(...)`（または `to_bytes`）の後なら再読み込みなしで動く。ADR-0041 D4 note と c115 のコメントは「同じセッションで追加したノート」「reload first」と書いている。
  拒否なので安全側（byte-identical は確認済み）だが、ADR-0039 § 10 / known-differences に行が無く、テストも無い。
- 修正案: note を「前回の保存以降に足したノートがあるシートでは `move_range` が `PartNotEditable`」に直し、ADR-0039 § 10 に行を足し、双子比較で byte-identical を固定する pytest を足す（c115 は reload の代わりに save で足りる）。

### m2（Minor）: 符号の混じったオフセットで上・左に出る `OffSheet` が `RefusedError` になる（§ 4 は「above or left」なら `TranslatorError`）。列方向の判定にテストが無い
- 根拠: `ws["B2"]="=A1"; ws.move_range("B2", rows=-1, cols=1, translate=True)` → upstream `TranslatorError`、本 PR `RefusedError ("move","OffSheet")`。
  理由の place は `... B2 formula: A1` と参照の綴りを持つので、Rust 側で方向（行 < 1 または列 < 1）を見分けられる（例: `MoveReason::OffSheet` の判定を `translated()` で上・左と下・右に分ける）。
  PR 本文の Open questions と ADR note には書いてあるが、ADR-0039 § 10 の行が無い。
  また変異「`rows <= 0 and cols <= 0` → `rows <= 0`」が生き残る（テストは `cols=0` の場合だけ）。
- 修正案: 方向を Rust 側で判定するか、残すなら ADR-0039 § 10 に行を足す。どちらでも、`cols=-1`（`TranslatorError`）と `cols=1` で `=XFD1`（`RefusedError`）の pytest を足す。

### m3（Minor）: 拒否で rich-text 記録を保つことにテストが無い
- 根拠: `self._rich.clear()` を `finally` の中へ移す変異（拒否でも記録を消す）が `test_openpyxl_compat_mr.py` で生き残る。拒否後に `CellRichText` を書いたセルが平文で読める退行を検出できない。
- 修正案: 拒否テストに、拒否の前に書いた `CellRichText` が拒否の後も `CellRichText` として読めることの assert を足す。

### n1（nit）: `errors.rs` が `Display` の文言（`"move_range refused: "` と最初の空白）から理由名を取り出している
- 根拠: `MoveRefused { reason }` の型情報は `CrateError` を通らないので、文言に結びついている。理由名は pytest で 3 種固定されているので、文言が変われば落ちる。
- 修正案（任意）: `MoveReason::name()` を出し、`CrateError` に `move_reason() -> Option<&'static str>` を足して型で取る。

### n2（nit）: 文書の残り
- ADR-0039 L652 の「`move_range` will detach the same way」は現在形に直せる。L219–220（M1 当時の「`move_range` is refused」）は経緯の記述なら残してよい。
- 読み取り専用のワークシートで `rows == cols == 0` は何も起こさずに戻る（upstream の `ReadOnlyWorksheet` には `move_range` が無く `AttributeError`）。ゼロでなければ `AttributeError` になるので実害は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）
