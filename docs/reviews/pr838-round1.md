# PR #838 review — round 1

Fixes #833. 対象 head は 284e2a18。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

## 確認したこと

- `sequential_equals_shadow_on_the_poi_fixtures` から外れたのは、新しい op 群の件数の floor だけだった。次の確認は残っている。
  - op ごとの逐次と Journal の比較（`p.step` が `Pair` の中で両側を進めて比べる）
  - fixture ごとの受理件数の floor
  - 全体の ok/refused
  - 種と failure persistence の扱い
- 新しい `the_poi_generator_draws_and_accepts_the_newer_groups` の作り:
  - `TestRunner::deterministic()` で各 fixture から 16 ケースを生成し、逐次側の `apply_seq` だけで受理を数える。#805 の `the_oracles_generators_draw_every_arm` と同じ方式で、種にもモードにも依存しない。
  - 群の分類（`StyleIndex(i)` で `i >= info.formats`、ClearValue、DynamicFormula、Row/Cols）は旧コードと同じ。
- 作者の報告:
  - seed 753 は修正前に PR モードと FULL モードの両方で落ち、修正後は通る。
  - seed 1〜50 と 753 を両モードで回し、102 回すべて通った。
  - `Lit::Dynamic` の腕を消す変異で新しい floor が落ちる。
- 現在の件数は DynamicFormula 18 / floor > 0 で、余裕は十分。

## nit

- n1: Journal 側が新しい群を受理することは、oracle が種ごとの op 列で確かめる（Journal 側だけが拒否すれば `p.step` の比較で落ちる）。一方、受理件数の floor は逐次側でしか数えない。両側が同じように拒否するようになる退行は、floor にも oracle にも見えない。ただし旧コードの floor も `p.step` の Ok を数えていたので、見えなかった範囲は同じ。直す必要はない。
