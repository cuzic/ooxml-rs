# PR #764 レビュー（Opus, round 4）

対象: docs/adr-0039-s1-note @ 23889e61

## 結論（先に）
round 3 の M1 は解消した。getter は upstream どおり `None` を返し、hidden シートもそのまま返す。保存時の 2 つの違いは § 10 の表に入った。
新しい Blocker/Major はない。converged: yes（Blocker 0 / Major 0 / Minor 1）。

## 前ラウンドの解消状況
- M1: 解消。upstream 3.1.5 で確かめた。`Workbook.active` の getter（`workbook/workbook.py` L153–161）は `IndexError` を握りつぶし、`None` を返す。
  `get_active_sheet`（`workbook/_writer.py` L28–46）は `visible_sheets[idx:]` の先頭、つまり idx 番目の可視シートを返し、空なら `None` を返す。
  note の本文と § 10 の 2 行は、この挙動と一致する。「without a known difference」の文言も消えた。

## Findings

### m1（Minor）: hidden シートの行で、upstream の 2 つの細部が抜けている
- upstream の `get_active_sheet` は、保存時に `wb.active = idx` を実行する。このため保存後の getter は可視シートを返す。§ 10 の行には「the getter matches」とあるが、保存後の getter は upstream と食い違う。
- 可視シートが idx 個以下のとき（`visible_sheets[idx:]` が空のとき）、upstream は `activeTab` を書かない。
- 修正案: § 10 の hidden シートの行に、この 2 点を 1 句ずつ足す。G-W7 の実装タスクで扱ってもよい。

## 確認したこと（問題なし）
- 範囲外の行の「G-W7 cannot write "none"」は、G-W7 の定義（シートを 1 つ取る `set_active_sheet(sheet)`、§ 7 の表 L443）と合っている。
- 差分は ADR の本文と § 10 の表だけで、ほかの節に矛盾はない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
