# PR #927 レビュー（Opus, round 1）

対象: fix/openpyxl-914-touch-scan @ 068ddd65（068ddd65 fix(openpyxl): keep touch cost flat after a far move_range）

## 結論（先に）
`_high` は「`_touched` のうち `r2 > _current_row` のもの」の上位集合として正しく保たれている。
走査を `max(r1, cr+1)..r2` に絞っても `_current_row` の結果は変わらない。差分ファズの各ステップで
不変条件を検査し、20 万ステップで違反も upstream との不一致も 0 だった。#914 の 2 乗の遅さは解消して線形になった。
ただし、`_structural` の `_high` 再構築を消すとふるまいが変わるのに、コミット済みのテストでは落ちない（m1）。
converged: yes（Blocker 0 / Major 0）。m1 はこの PR で直すことを勧める。

## 前ラウンドの解消状況
初回。

## 確認したこと
- `_touched` と `_current_row` を書く場所は、`__init__`、`_touch`、`append`、`_structural`、`move_range` だけ（grep で確認）。
  - `__init__`: `_touched` は空、`_high` も空。load 時もこの経路を通る。
  - `_touch`: `_touched` と同じタプルを `_high` に足す。`_current_row` は上がるだけで、
    上がって範囲外になった要素は次の呼び出しで取り除く。
  - `append`: `_current_row` を上げるだけなので、`_high` が上位集合のままで足りる。
  - `_structural` と `move_range`: `_current_row` が下がりうる唯一の経路で、どちらも `_high` を作り直す。
    native が拒否した場合は後続の処理に進まず、`_touched` と `_current_row` は変わらない。
  - `_high` ⊆ `_touched` も成り立つ。
- 走査範囲の絞り込みが同値であること: `_current_row` 以下の行は `max(cr, top)` に効かず、
  `cr` より下の行を覆う矩形は `_high` に入っている。`max(r1, cr+1) <= r2` は `r2 > cr` から成り立つ。
- 差分ファズ（#922 のファズを拡張した）:
  - 追加した操作: 遠い `move_range`（10〜40 行下）、`ws.values`、値 None の代入、拒否される操作。
    拒否される操作は ooxml 側だけで呼ぶ（画面外への move_range、`insert_rows(1, 1048576)`、`insert_cols(1, 16384)`）。
  - 毎ステップ、不変条件 `sorted(h for h in _high if h[2] > cr) == sorted(t for t in _touched if t[2] > cr)` と
    `_high ⊆ _touched` を検査し、upstream 3.1.5 と min/max/dimensions/`_current_row`/`values` を比べた。
  - 新規ブック、`load_workbook` から始める系列、幅広パラメータで計 12,000 試行、約 20 万ステップ。
    不変条件の違反 0、不一致 0。#915 の stale 行は無効化した系列も含む。`_high` の最大長は 10。
- 手書き変異:
  - `move_range` の再構築を外す: PR のテストで落ちる。
  - `_touch` で `_high` へ追加しない: 同値変異。追加しない矩形の `cr` より下の部分は既存の `_high` が覆っており、
    ファズでもふるまいの差は 0。
  - `_structural` の再構築を外す: m1。
- 手元: `pytest tests -m "not fault_injection" -k "openpyxl or compat"`: 313 passed, 1 xfailed。
  同じファイルに触る open PR なし。

## 残るコストとメモリ（#914 の目的に対して）
負荷平均 22 の機械で 1 回ずつ測った参考値（read 5,000 × 10、tracemalloc なし）:

| 読む行数 | move あり | move なし | upstream |
| --- | --- | --- | --- |
| 2,500 | 0.64 s | 0.16 s | — |
| 5,000 | 1.24 s | 0.36 s | 0.09 s |
| 10,000 | 2.42 s | 0.65 s | — |

- 2 乗から線形になった。#914 の問題（読む行数の 2 乗）は解消している。
- 残る約 3.5 倍の差は `_touch` が原因ではない。cProfile では 1.35 s のうち 0.82 s が
  `read_range` の 1 セルずつの native 呼び出しで、`_touch` の累計は 0.17 s。
  move で下に stored 行がある場合の読み取り経路の問題なので、別の follow-up にする（Major ではない）。
- `_touched` が 1 回の読み取りごとに 1 矩形ずつ伸びる（5 万件で約 10 MB）のは、move なしでも同じで、この PR 以前からある。
  upstream も同じ数の Cell を持つ（tracemalloc の peak はほぼ同じ、約 10 MB）。矩形の結合は follow-up でよい。

## Findings
### m1（Minor）: `_structural` の `_high` 再構築を外す変異が、コミット済みのテストで生き残る
- 根拠: その 1 行（`s(self, "_high", [t for t in self._touched if t[2] > self._current_row])`）を消しても、
  `test_openpyxl_compat_mr.py` は 13 passed のまま。一方でファズでは 1,500 試行あたり 1〜6 件、upstream と食い違う。
  決定的な再現:
  ```python
  ws.cell(2, 4).value = 1
  ws.move_range("D2:F4", rows=4, cols=-1)
  ws.insert_cols(4, 1)
  ws.delete_cols(4, 2)
  # upstream: _current_row 5。変異: 8（次の append が 9 行目に入る）
  ```
  現在のコードのふるまいは正しい。テストの穴。
- 修正案: 上の系列を `_current_row` と append 先の行で比べるテストを足す。または、#922 のランダムテストで毎ステップ
  `_high` の不変条件を assert する（両方の再構築の変異が落ちる）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
