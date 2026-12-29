# PR #812 レビュー（Opus, round 1）

対象: perf/journal-read-after-write @ 8126834dac61fccdc312149fe77803a8b239c848

## 結論（先に）
`read_range` はまず、最初に問い合わせられた時点で止まる mask で 1 回読み、mask が一度も呼ばれなければその結果を返す。
mask が呼ばれるのは cache を持つ数式セルだけで、呼ばれなかった読みは calc inputs に依存しないので、結果は以前と同じになる。
最初の読みが変えるのは、その sheet の context・styles part・shared strings の読み込みキャッシュだけで、どれも冪等であり、出力は変わらない。
converged: yes。

## 確かめたこと
- `read_range_with_cache_mask`（read_range.rs:267）が mask を呼ぶのは、`would_strip` が `Some` のときに、範囲にかかる数式結果の矩形に入る候補だけ。最初の読みも `Some` を渡すので、呼ばれる条件は 2 回目の読みと同じ。
- test-only の selector（read_range.rs の 118/211/246 行）を通る経路でも、mask が呼ばれれば 2 回目の読みで以前と同じ selector が使われる。
- 回帰テストは時間ではなく再構築の回数を数え、`NormMutant::ReadAlwaysInputs` は `named_mutant!` に登録されている。

## Findings
### m1（Minor）: PR 本文の `Fixes #745` で Issue が閉じるが、cache を持つ数式セルの読みは二乗のまま残る
- 根拠: ADR-0024 note と PR の Open questions のとおり、cache を持つ数式セルが範囲にあると、generation ごとに O(tracked cells) の再構築が走る。openpyxl 互換の層で数式セルを読むループでは、これがまだ効く。
- 修正案: マージ後に、残りの部分（per-key の無効化）を追う follow-up Issue を立てる（レビュアーが立てる）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
