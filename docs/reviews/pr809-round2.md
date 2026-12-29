# PR #809 レビュー（Opus, round 2）

対象: loop-m1u8 @ a28bde320fa05dd9086da260bd1ccc15cba8c35f

## 結論（先に）
M1 と m1–m3 はすべて直った。M1 は上流 v4.0.1 のソースで経路を確かめた（`correctShadowOptions` の呼び出しは
`gen-objects.ts:275,461,1099` のみで addShape は通らず、`gen-xml.ts:523` の `Math.round((angle || 270) * 60000)` だけ）。
main の取り込みの衝突解消は両側を残しており、main のテストや主張は弱まっていない。新しい Blocker/Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`normalize.mjs` の `shadow()` は addShape だけ `Math.round(angle * 60000)`、addText/画像は従来どおり先に丸める。
  falsy の 0 は `or()` で先に 270 になるので上流の `angle || 270` と一致。テストは addShape 0.4→24000、45.5→2730000、
  90.5→5430000、addText 0.4→16200000、45.5→2760000 を固定。分岐を消す手書き変異で model test が 1 件落ちる。ADR の Shadow values 節と unit 8 note も訂正済み。
- m1: 解消。unit 8 note に上流 shape/text `a:innerShdw` の閉じタグ誤りを既知の差として記載。
- m2: 解消。拒否の「negative」は `rectRadius` に限定し、負の `rotate` は受け入れると明記。
- m3: 解消。`deck.rs` で重複した adj 名を `InvalidPlan`（`geometry/adj/1`）で拒否、テスト追加。検査を無効にする変異で `shadow_refusals` が落ちる。

## main の取り込み（`git show --remerge-diff a28bde32`）
- `deck.rs` import: 両側の型（LineEnd/ShadowKind/ShadowSpec と TabStop）を残す。
- `plan.rs` `check_json`: adj の組の規則に main の `tabStops` を追加。
- contracts: 本 PR の `line`/`shadow` と main の `bullet`/`tabStop` を両方残す。
- model test: addText 拒否リストは `['lang','strike','isTextBox','constructor']`（両側が外したキーを外す、round 1 の指示どおり）。
  main の bullet/tabStops のテストブロックはすべて残る。addShape と e2e の拒否プローブは `glow` に変更（#808 と衝突しない）。
- ADR: unit 7・unit 4 の note は無変更で、unit 8 はその後ろ。`git diff f6ceaa0d a28bde32` の削除行は本 PR の意図した置換と
  `Color::spec` の `hex_color` への抽出（挙動同じ）だけ。

## Findings
なし。

## 確認したこと
- 手元: `cargo test -p ooxml-pptx-wasm --all-features`（plan 31 pass ほか）、`node --test packages/pptx/test/pptxgenjs-model.test.mjs`（60 pass）。
- e2e（wasm ビルドと python-pptx の読み戻し）は CI に任せた。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
