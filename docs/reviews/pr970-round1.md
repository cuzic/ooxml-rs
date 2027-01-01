# PR #970 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m1-slides @ db7086b0e1864fe64f82b6cf4187c617e0ea7681

## 結論（先に）
`bkgd`・`isTextBox`・`border`・`pres.shapes` は上流 v4.0.1 と一致し、拒否も §5 の範囲に収まっている。
ただし `slide.color` が、placeholder に渡した **文字列（と数値）の text** にも効き、上流と違う色を `Ok` で書く（M1）。
ADR note と PR 本文の「placeholder の run にも効く」も、この場合について誤っている。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 なので無し。

## 確認したこと（プローブ）
上流（node_modules の pptxgenjs@4.0.1）と ours で同じ呼び出しから pptx を作り、`dump.py` の出力を比べた
（ours の wasm は Rust 未変更なので同じ Rust commit のビルドを流用）。`deck.core`・`layout`・`notes`・
placeholder の geometry・`Table 0/1` の名前は既知の差として除いた。

- `bkgd`: 文字列（hex・`#` 付き・scheme）、`bkgd` → 画像背景、`bkgd` → `background = null`、
  `null` の後の `bkgd` は一致。`bkgd` の上書き、`bkgd` の後の `background` の色、object 形は拒否。
  上流の `set bkgd`（dist `pptxgen.cjs.js:2778-2786`）と `addBackgroundDefinition`（`:2652-2667`）を読み、
  拒否した場合はどれも値が黙って捨てられることを確かめた（§5 に合う）。拒否時に状態は変わらない
  （検査が代入より前）。
- `slide.color`: run → shape → slide → 黒、`addText` 時点で読むこと、`null` で消すこと、`transparency`
  との組み合わせ、scheme 色、表（autoPage の続きのページも含む）で無視されることは一致。
  placeholder の run 配列も一致。placeholder の文字列は不一致（M1）。
- `isTextBox`: `true`/`false`、`shape` 付きの `addText` で `txBox="1"` が一致。上流は真値なら何でも
  `txBox="1"` を書き（`:5413`）、`addShape` と placeholder にも書く。ours はこれらを拒否する（fail closed、
  PR 本文に記録あり）。
- `border`: 上流の gen-xml が `border` を読むのは表のセル（`:5343-5354`）とチャートだけで、
  `addTextDefinition` も触らない。text shape には何も書かない、は正しい。出力も一致。
- `pres.shapes`: 上流インスタンスの `shapes` と 184 項目すべて、キー順も値も一致（`accentCallout3=4` のような
  上流の誤記も含む）。`LINE_CALLOUT_4` は `INVALID_VALUE`、`CUSTOM_GEOMETRY`/`FOLDED_CORNER` は
  `UNSUPPORTED_OPTION` で、ADR note の記述どおり。
- `dump.py` の `cNvSpPr@txBox`: `p:nvSpPr/p:cNvSpPr` から読み、xsd:boolean の `1`/`true` を真とする。
  正しい。harness テストの変異（`txBox="1"` を足す）で差として出る。
- 手元: `node --test`（model・generated 168 pass）、`generate-compat-table.mjs --check`、
  `harness.test.mjs`（4 pass）、`scoreboard.mjs --check`（M1 4/7、全体 4/81）。
  CI: PPTX package tests と PptxGenJS harness は pass。Rust job はレビュー時点で実行中（Rust は変更なし）。

## Findings

### M1（Major）: `slide.color` が placeholder の文字列 text にも色を付け、上流と違う出力を `Ok` で書く
- 根拠: 上流の `Slide.addText` は文字列・数値を `[{ text, options }]` にし、その `options` は top-level の
  `opts` と **同じオブジェクト**（dist `pptxgen.cjs.js:2901`）。`cleanOpts` は `itemOpts.placeholder` があると
  色を決めない（`:2526-2528`）ので、placeholder への文字列 text の run には色が付かず、layout の色を継ぐ。
  run 配列の場合だけ、各 run の options に `placeholder` が無いので `target.color` が効く。
  ours は `textObject` で `style(o, '', { color: slideInk }, inherit)`（`normalize.mjs:1086`）とし、
  文字列の場合も slide の色を付ける。
  プローブ: `defineSlideMaster` に body placeholder を置き、`s.color = '00FF00'; s.addText('ph', { placeholder: 'body' })`
  → 上流は run の色なし、ours は `srgbClr 00FF00`（数値 `5` でも同じ）。
  ADR-0037 note（`slide.color` の項「It also colours the runs of a placeholder text」）と PR 本文の判断も、
  この場合について誤り。placeholder と `slide.color` の組み合わせのテストが無い。
- 修正案: placeholder（`inherit`）で text が文字列か数値のときは `slideInk` を渡さない。
  run 配列と文字列の両方を model テストに足し、note を「run 配列の run にだけ効く」に直す。

### m1（Minor）: 何も失わない `bkgd` の代入まで拒否する
- 根拠: `slide.bkgd = null`（上流は `_bkgd` を消すだけで何も書かない）と、同じ値の `bkgd` の 2 回目は、
  どちらも値が黙って捨てられる場合ではないが `INVALID_VALUE` になる。安全側の過剰拒否。
- 修正案: 必要なら follow-up で `null` を「未設定に戻す」として受け付ける。現状のままなら note に拒否として書く。

### n1（nit）: `border` が object でないときのエラーの option 名が `border.` で終わる
- 根拠: `border: [{ pt: 1 }, …]` → `INVALID_VALUE at slide.addText.border.`（`options(api, value, 'textBorder', 'border.')`
  の接頭辞がそのまま出る）。
- 修正案: object でない場合は option 名 `border` で報告する。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）
