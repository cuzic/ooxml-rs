# PR #884 レビュー（Opus, round 1）

対象: fix/xlsx-878-array-fullcalc @ 33c3fd2c

## 結論（先に）
修正の層は正しい。R3 の flag 判定（`calc_strip_deps` の `others` と `finish_calc_with` の `stripped`）だけを変え、
strip 集合そのものは変えていない。oracle 1 の Journal 側の述語（`predicates.rs`、ADR-0039 A-write）は
すでに「content-changed な配列 anchor の結果セル」を変更セルに数えており、この PR で製品が述語に合った。
書いた範囲の外のセルは従来どおり数えるので、flag を誤って抑える経路は見つからなかった。converged: yes。

## 確認したこと
- **外側の依存セル**: `in_seed_results` が免除するのは、content seed の矩形（`content_seed_rect`、現在の census）の
  内側で、seed 自身ではないセルだけ。スピル範囲や結果範囲を読む外側の数式は、矩形 seed の推移的な
  dependents として `deps.cells` に入り、従来どおり `others` を立てる。自分の範囲を読む配列（循環参照）の
  結果セルは strip されるので、Excel が古い cache を表示することはない（anchor は J1a (a) により cache を持たない）。
- **`stripped` の書き換え**: `strip.sheets` の positions と `strip.cells` は `plan_strip` で同時に埋まる
  （positions が空でないときだけ）ので、集合としては同じ。seed 自身の strip（後の書き込みによる strip-later）は
  `*k != (s, at)` で除外されないので、今までどおり数える。
- **Part A**: 逐次側（`plan_writes` の `has_other_dependents`）は変えていない。呼び出しごとに flag を立てるので、
  逐次側の flag は Journal 側より多いまま（C3a (b)）。`finish` の「Journal が立てるなら逐次側も立てる」も成り立つ。
  P は flag の差を比べないので、Journal == sequential の比較は崩れない。
- **テスト**: 固定ケースが 2 つあり、乱数は使っていない。`full_calc_scenario` で `kills_hook(ArrayResultsStripCounts)` を確かめている。
  フックは `others` と `stripped` の両方を同時に元へ戻す。このケースでは D1 が依存セルでもあり strip 対象でもあるので、
  片方だけ戻しても flag が立って落ちる。
- **proptest-regressions**: `oracle1.txt` に追記された `cc` 行は、既存の 58 行と同じ形式。#878 で縮小されたケースで、
  コミットするのが既存の慣行。適切。
- **競合**: edit.rs と mutant_hooks.rs に触る open PR はほかに無い。

## Findings
### m1（Minor）: 免除が効く非循環のケースに固定テストが無い
- 根拠: 2 つの固定ケースはどちらも、配列が自分の範囲を読む循環のケース。より現実的な経路はテストされていない。
  例: `set_number(X1, 2)` の後に `set_array_formula(A1, "X1*{1,2}", A1:B1)` を書く。B1 は X1 の dependent として
  矩形内にあり、この PR で `others` を立てなくなった。この経路を確かめているのは oracle の乱数ケースだけ。
- 修正案: 上の 2 手のケースを `array_write.rs` に足し、Journal 側の flag が下りること（逐次側は立つこと）を固定する。
  同じケースに A1:B1 を読む外側の数式（例: `D1 = SUM(A1:B1)`）を加え、flag が立つ逆向きのケースも加える。

### n1（nit）: `seed_result_rects` が単一セル seed も含めて毎回作られる
- 根拠: `in_seed_results` は seed 数 m に比例する線形走査で、免除される候補ごとに呼ばれる。結果範囲が大きく、
  多くの書き込みと同じセッションにある自己参照配列では、O(依存セル × seed) になる。
  `calc_strip_deps` は `would_strip` の呼び出しごとにも走る。
- 修正案: `rects` を矩形が 1 セルより大きい seed（配列・データテーブルの anchor）だけに絞る。そうすれば seed 自身の比較も不要になる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
CI はレビュー時点で pending（"test, clippy, codegen --check" を含む）。マージ前に全緑を確認すること。
