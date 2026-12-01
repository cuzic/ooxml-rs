# PR #197 レビュー（Opus, round 2）

対象: core/xlsx-ej-c3b @ 30c62bdd3d0662228c2e62d4395b5db3ee7d67d2

## 結論（先に）
M1・M2 は挙動で解消を確認した（M1 の再現テストは緑、per-cell は cone に比例）。writer index のキャッシュは、census を変える経路
（`apply_steps` の追加・削除・hand-off、`restore_cell`、構造操作・名前・シート操作の `rebuild`、autofilter）をすべて押さえており、
Journal と同じ入力を組み立てたランダム照合では不一致 0。
残るのは、既存の `everything_closure` が `apply_steps` で落とされないために、Journal が渡さない形の入力で `pending_strips` と
`would_strip` が食い違う件（Minor）と、`Graph::add` 側の無効化にテストが無い件（Minor）。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`would_strip_style_seed_on_cyclic_array_anchor`（round 1 の再現そのもの）が緑。ランダム照合でも style seed を含む 21,000 回で不一致 0。
- M2: 解消。`would_strip` は `Graph::cone` と cone に制限した walk だけを回す。`would_strip_cost_follows_the_cone` は
  全 bucket 走査・cone なしの変異で落ちる（PR 本文の変異 (b)(c)）ので、費用の上限として意味がある。
- m1: 文書化で対応済み（doc コメントと ADR-0024 note）。
- m2: #187 が引き続き `edit.rs` に触る。マージ時に main 取り込み（Codex）。

## プローブの概要（コミットしていない）
- ランダム照合 A（任意の入力）: 2 シート、6×5 に値・式（`+`、`SUM`、別シート、名前 `nm`、`INDIRECT`、`NOW()`、`CELL`、
  静的/動的配列、共有式）を置いた Base を開き直し、ライブの Deferred セッションで、値・キャッシュ付き/無し式・`remove_formula`・
  `clear_value`・配列・動的配列・共有式・`set_defined_name`（global/local）・行の挿入削除・シート改名/追加/移動・書式を
  1 手ずつ実行し、その間に問い合わせを挟む（graph と writer index が温まった状態で次の変更が来る）。
  問い合わせごとに、ライブの `would_strip`（全セル）、ライブの `pending_strips`、`fork()` での `finish_calc` が実際に消した集合、
  同じバイト列を開き直した `pending_strips` の 4 つを比較し、問い合わせ前後の `to_bytes()` 一致を確認。
  4,200 回（空でない集合 2,893）で不一致 3（下の m1）。バイト変化 0。
- ランダム照合 B（Journal と同じ入力）: 同じ変更列で、seeds / written / cached を実際に内容が変わったセルと seq から組み、
  書式は `style_sensitive()` のときだけ style seed にし、構造・名前・シート操作の前と 1/3 の確率で `finish_calc`（Commit 相当）を挟む。
  21,000 回（空でない集合 4,007）で不一致 0。
- A の 3 件は、`apply_steps` で `forget_reverse` の代わりに `forget_everything_closure`（reverse も落とす）を呼ぶと
  21,000 回で 0 件になる（原因の確認）。
- 変異: `Graph::add` から `forget_reverse()` を外すと、PR の `pending_strips_tests` 26 件はすべて緑のまま、照合 A では 124 件の不一致。

## Findings

### m1（Minor）: `apply_steps` が `Everything` closure を落とさないので、Journal 外の入力で `pending_strips` ≠ `would_strip`
- 根拠: `apply_steps` は formula を削除するとき（`w.target`）に `g.forget_reverse()` だけを呼び、`everything_closure` は残す（main からの既存挙動）。
  `NOW()` などの `Everything` 式を値で上書きすると、`dependents()`（`pending_strips` / `finish_calc`）は消えた式経由の依存を
  キャッシュから足し続けるが、`dependents_within`（`would_strip`）は毎回作り直すので足さない。照合 A の 3 件はすべてこの形で、
  `would_strip` と開き直した `pending_strips` が一致し、ライブの `pending_strips` と `finish_calc` が余分に 1 セル消す。
  ただし余分なセルは上書きされたセルの依存なので、そのセルが seed に入る Journal の入力（照合 B）では表に出ない。
  安全側（キャッシュを余分に消し、`fullCalcOnLoad`）。
- 修正案: `apply_steps` の該当分岐を `g.forget_everything_closure()` にする（`forget_reverse` も兼ねる）。1 行で、照合 A は 0 件になる。

### m2（Minor）: `Graph::add` での writer index の無効化にテストが無い
- 根拠: `Graph::add` の `self.forget_reverse()` を外しても PR のテストは全部通る（`would_strip_after_hand_off_and_removal` は
  `apply_steps` 側の分岐で落ちるだけ）。新しい formula が加わった後に温まった index を使う経路を誰も見ていない。挙動は正しい。
- 修正案: 温めた後に新しい式（`B9 = A1+1` のような既存 seed の依存）を書き、`would_strip(B9)` が `pending_strips` と一致するテストを 1 つ足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
