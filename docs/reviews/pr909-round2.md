# PR #909 レビュー（Opus, round 2）

対象: impl/adr0041-move-openpyxl @ 06a38cfe8ea65027fc10a9d3413f509fe321b22a

## 結論（先に）
m1・m2・m3・n2 は直り、テストと変異で確かめた。M1 の修正は round 1 のプローブ（c120）を通すが、
`move_range` を 2 回続けると再び upstream とずれる。`D` を高さのある矩形として `_touched` に入れたため、
「touched 矩形は 1 行」という前提（`_core.py` L875 のコメント）が崩れ、次の移動で行を丸ごと失う（M2）。
また `_current_row` を `S` の最終行まで無条件に上げるが、upstream が上げるのは新しく作ったセルの行だけで、
前の移動で置かれたセルを動かしても上がらない（M3）。どちらも `Ok` のまま `append` の行や `dimensions` が変わる。
converged: no（Major 2）。

## 前ラウンドの解消状況
- M1: 一部解消。round 1 のプローブ 3 つと c120 は upstream と一致する。2 回目の移動で崩れる（M2、M3）。
- m1: 解消。ADR-0041 note と ADR-0039 § 10 の行を直し、c121（known）と双子比較の byte-identical pytest を追加。保存の後は動くことも pytest で固定。
- m2: 解消（残す判断）。§ 10 に行、c122（known）、`cols=-1` → `TranslatorError` と `=XFD1` → `RefusedError` の pytest。変異「`rows <= 0 and cols <= 0` → `rows <= 0`」は落ちるようになった。
- m3: 解消。`self._rich.clear()` を `finally` に移す変異が落ちるようになった。
- n2: 解消（L652 を現在形に）。

## 確認したこと
- `maturin develop --release` の上で `test_openpyxl_compat_mr.py` / `_c1.py` / `test_errors.py`: 119 passed。
  ハーネス `--check`: pass=110, known=62, unsupported=1, fail=0（docs/compat/openpyxl.md と一致）。
- 手書き変異: `_current_row` を上げない → 落ちる。重なり判定の右側の切れ端（`b2 > c2`）を捨てる → pytest では**生き残る**
  （ハーネス c120 の `middle` が見ているはず。pytest には無い）。
- openpyxl 3.1.5 との比較（`(min_row, max_row, min_col, max_col, dimensions)` と移動後の `append` の行）:
  重なりのある上・左への移動、`S` が格子の外へはみ出す移動、1 回の移動はどれも一致した。

## Findings

### M2（Major）: 移動先 `D` が複数行の矩形として `_touched` に入り、次の `move_range` でその矩形が丸ごと消える
- 根拠: 差し引き（`_core.py` L871–880）は「touched 矩形は 1 行」を前提に左右の切れ端だけを残すが、
  L881 の `new.append((r1 + rows, c1 + cols, r2 + rows, c2 + cols))` が複数行の矩形を入れる。
  次の移動の `S` がその矩形の一部の行に重なると、上下の行が捨てられる。
  ```python
  ws["A1"].value; ws.move_range("A1:A5", rows=3); ws.move_range("A6", cols=1)
  # openpyxl 3.1.5: min_row 4, max_row 8, 'A4:B8'   ours: 6, 6, 'B6:B6'
  ws["A1"] = 1;  ws.move_range("A1:A5", rows=3); ws.move_range("A6", cols=1)
  # openpyxl 3.1.5: 'A4:B8'                          ours: 'A4:B6'
  ws["A1:C10"]; ws.move_range("A5:C10", rows=1); ws.move_range("A6:C6", cols=5); ws.insert_rows(1); ws.append(["x"])
  # openpyxl 3.1.5: 'x' at A13, 'A2:H13'             ours: 'x' at A8, 'A2:H8'
  ```
  3 つ目は `_structural` が `_current_row` を `_extent()` から取り直すため、`append` が別の行に書く。
- 修正案: 矩形の差を一般形で取る（上・下・左・右の最大 4 片）。重なる行の外側の上下の片を残せばよい。
  上のプローブを pytest に足す。

### M3（Major）: `_current_row` を `S` の最終行まで無条件に上げる。upstream は `S` に新しく作ったセルの行までしか上げない
- 根拠: upstream の `_move_cell` は `_get_cell` を呼び、セルが無いときだけ `_add_cell` で `_current_row` を上げる。
  前の移動で置かれたセル（`_cells` に直接入り、`_current_row` を上げていない）を動かしても上がらない。
  ```python
  ws["A1"] = 1; ws.move_range("A1", rows=4); ws.move_range("A5", cols=1); ws.append(["x"])
  # openpyxl 3.1.5: 'x' at A2   ours: 'x' at A6   （値なしの ws["A1"].value でも同じ）
  ws["A1:C3"]; ws.move_range("A1:C3", rows=2, cols=2); ws.move_range("D4", rows=-3); ws.append(["x"])
  # openpyxl 3.1.5: 'x' at A4   ours: 'x' at A5
  ```
  移動を 2 回続けるだけで `Ok` のまま `append` の行が変わる。
- 修正案: `S` の行を下から見て、`_touched`（差し引く前）に覆われていないセルを含む最初の行まで `_current_row` を上げる。
  `_current_row` より下にある既存のセルは前の移動の `D` だけで、それは `_touched` に入っているので、`_touched` だけ見れば足りる
  （読み込んだセルは読み込み時の `_current_row` 以下）。上のプローブを pytest に足す。

### m4（Minor）: 重なり判定の右側の切れ端を捨てる変異が pytest で生き残る
- 根拠: `new.append((a1, c2 + 1, a2, b2))` → `pass` で `test_openpyxl_compat_mr.py` は 9 passed。
- 修正案: c120 の `middle` 相当（`ws["A1:E1"]; ws.move_range("B1:D1", ...)` の後の `max_column`）を pytest にも入れる。

### n3（nit、この PR の外）: `ws["A6:C9"]; ws.delete_rows(1, 3)` の後の `min_row` が upstream 1、本実装 3
- 移動と関係なく main にある差。known-differences にあるかは確かめていない。follow-up の候補として記録だけする。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）
