# PR #970 レビュー（Opus, round 2）

対象: impl/pptxgenjs-m1-slides @ bb6b672453c0a4b1f968550304989d993777c777
（round 1 の修正 c1a44a6f、main（#964）の取り込み bb6b6724）

## 結論（先に）
round 1 の M1・m1・n1 は、上流 v4.0.1 を動かした比較で直っている。マージコミットは #964 の変更を落としても
二重にしてもいない。demo_text 01 の pass は本物で、slide の背景色・文字色・`txBox` が一致し、残る差は
前からある known difference（id、name、layout）だけ。新しい Blocker / Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1（placeholder の文字列に slide.color）: 解消。placeholder に文字列・数値・空文字列・改行入りの文字列を
  渡すと上流も ours も run の色なし。placeholder に run 配列を渡すと上流も ours も slide の色（run の色が優先）。
  top-level の `color` は両方ともその色。placeholder でない文字列には slide の色が付き、一致。
  `runsOwnOptions` を外す変異で model test が 1 件落ちる。ADR note の記述も上流の挙動と合っている。
- m1（`bkgd = null` と同じ値の再代入）: 解消。`bkgd=null`（背景なし・`bkgd` の後・`background` の色の後）、
  同じ値の 2 回目、小文字 hex は上流と出力が一致。`bkgd` → `null` → `background` の色も一致（上流も置き換えない）。
  拒否が残るのは、上流が値を黙って捨てる場合だけ: `null` の後の別の `bkgd`（上流は最初の色を保つ）、
  画像背景の後の `bkgd`、同じ値の再代入の後の `background` の色。早期 return を外す変異で model test が 1 件落ちる。
- n1（`border` の path）: 解消。配列は `INVALID_VALUE at slide.addText.border`。

## 確認したこと
- remerge-diff（`git show --remerge-diff bb6b6724`）: ADR 末尾は main の unit A の note をそのまま残し、unit B の
  note はその後ろに置き、Result だけを新しい数値に直している。model test の拒否キーは main の `baseline` と
  このブランチの `autoFit`。harness.test.mjs は strike/u と txBox の両方の検査が 1 回ずつある。
  compat table と scoreboard は作り直したもの（`generate-compat-table.mjs --check`・`scoreboard.mjs --check` が手元で通る）。
  衝突しなかったファイル（contracts、dump.py、run-demo.mjs の `NESTED`、normalize.mjs）に二重の定義は無い。
  main との差は、このブランチの変更とレビューファイルだけ。
- demo_text 01: 両方のライブラリで `run-demo.mjs` を実行して `dump.py` の出力を生のまま比べた。
  背景（`030303`）、10 個の shape の `txBox`、全 run の色（`9F9F9F` 19 個と alpha を含む）は一致し、
  差は `id`・`name`・`layout` だけ。どれも `known-differences.json` に前からあり、この PR はこのファイルを変えていない。
- 手元（Rust は同じ commit の wasm を流用）: `node --test`（model・generated 180 pass）、compat table の check、
  `harness.test.mjs`（4 pass）、`scoreboard.mjs --check`（M1 7/10、全体 7/81）。
- CI（bb6b6724）: PPTX package tests（ci-node.sh）、PptxGenJS harness と scoreboard、Rust の test/clippy/codegen は pass。
  LibreOffice manual-check はレビュー時点で実行中。

## Findings
無し。

残した過剰拒否はどれも安全側で、follow-up も不要と判断した（`background = { color: X }` の後に同じ X を
`bkgd` に代入する場合と、`border: null`）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
