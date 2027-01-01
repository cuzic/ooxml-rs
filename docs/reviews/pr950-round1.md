# PR #950 レビュー（Opus, round 1）

対象: test/pptxgenjs-harness @ 9fabd323dade1ed84ad3b6890b0a03ffad072989

## 結論（先に）
ハーネスの骨格（両ライブラリ同一の setup、harness id による照合、コントラクトから計算する M1 分類、
全 7 モジュール 81 枚の分母、`--check`、CI ジョブの追加のみ）は ADR-0037 § Conformance に沿っている。
分類の 10 → 4 の食い違いは 6 枚ともデモが実際に契約外のオプションを使っており、ハーネスは正しく、
ADR の表が誤り。ただし `dump.py` が M1 契約のオプションの書く XML を読んでいない箇所があり、
差があっても pass になる（M1）。converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## Findings

### M1（Major）: dump.py が M1 オプションの出力の一部を読まず、差があっても pass になる
- 根拠: upstream の `demo_image` 出力の slide4.xml を手で変え、dump を `compare()` に通したところ
  差分は 0 件だった。変えたのは次の 3 点。
  - slide number の `a:lstStyle/a:lvl1pPr/a:defRPr` の `sz` を 1200 から 4800、色を 0088CC から FF0000
  - `a:fld/a:rPr@b` を 0 から 1
  - 見出し表セルの `a:lnL` の `a:noFill` を削除（線が theme 既定になる）、`a:lnR` の `a:noFill` を赤の `gradFill` に置換

  読んでいない箇所は次のとおり。
  - `slide.slideNumber` の `color`/`fontSize`/`fontFace`/`bold`（upstream は `lstStyle` の `defRPr` と
    `fld/rPr@b` に書く。`node_modules/pptxgenjs/dist/pptxgen.cjs.js:5696-5715`）。
    `paragraph_of` は `fld` の type と text しか読まず、`lstStyle` も読まない。
    image 01–05 はすべて `slideNumber.color` を使う。
  - 表セルの罫線の塗り種別。`cell_of` の borders は `w`/`dash`/`solidFill` の色だけを読み、
    `noFill`、塗り無し、`gradFill` を区別しない。見出し表（M1）の `border` の null/0 は `noFill` で書かれる。
  - 線の矢印（`a:headEnd`/`a:tailEnd`）。`line_of` は読まないが、`line.beginArrowType`/`endArrowType` は M1 契約にある。
- 修正案: `dump.py` で次を読む。
  - slide number の `lstStyle` の `defRPr`（sz、色、latin/ea/cs）と `fld` の `rPr`
  - 罫線と線の塗り種別（`fill_of` 相当）と head/tail
  
  そのうえで、上の 3 種の変異が差として出る単体テストを `harness.test.mjs` に足す
  （dump の変異テストとして最低 1 つ）。

### m1（Minor）: ours 側の出力位置が addSlide 成功数で、autoPage が入ると位置照合になる
- 根拠: `run-demo.mjs:177` と `:238` で、ours は `produced` を出力インデックスと総数に使う。
  open の #948（ours の autoPage、`pptxgenjs-option-contracts.mjs` と ADR-0037 を触る）が入ると、
  autoPage のスライド以降で ours の index が 1 枚ずつずれ、別のスライドと比較する。
  ADR は「位置ではなく id で照合」と定める。PR の Open question 6 で自覚されている。
- 修正案: #948 のマージまでに、ours の出力から slide 数を得る（出力 deck の slide 数と record の差から
  autoPage 分を割り当てるか、テスト専用の件数取得を使う）。#948 側でスコアボードの再生成も要る。

### m2（Minor）: 「setup refused」の範囲と、読み取りでの拒否の記録が不正確
- 根拠: 次の 2 点。
  - `scoreboard.mjs:124` は `ours.module_.refusals` をすべて「setup refused」とする。
    ここには setup 後の pres レベルの拒否や、デモ関数の例外（`run-demo.mjs:229`）も入る。
  - `wrapSlide` の get（`run-demo.mjs:151`）は、拒否された非関数プロパティの読み取りについて、
    refusal は記録するが feature は記録しない。そのスライドは M1 と分類され、「Not M1」欄が空のまま fail する
    （pres 側の get は feature も記録しており、扱いが揃っていない）。

  現状のデータでは結果は変わらないが、分類の根拠表示が誤る。
- 修正案: setup の拒否とそれ以降のモジュールの拒否を分けて記録する。slide の get でも拒否時に feature を記録する。

### m3（Minor）: 現行デモでは使われないが、dump と分類に漏れがある
- 根拠: 次のとおり。
  - `rtlMode`（`a:pPr@rtl`、`p:presentation@rtl`）を読んでいない。
  - `pres.theme` のフォント（theme part）を読んでいない。ADR の dump 列挙自体にも無い。
  - `pres.theme = {…}` は `contracts` に `pres.theme` が無いので、`pres.theme.headFontFace` が unsupported に分類される。
  - 色の修飾子（`lumMod` など）、`pic` の `spPr` の fill、`tableStyleId` を読んでいない。

  m5 の生成ケースが入ると効いてくる。
- 修正案: `contracts` に `pres.theme` のキーを足し、dump で rtl と theme フォントを読む。
  ADR の dump 列挙にもこの 2 つを足す。

### nit
- n1: `refuse_dtd` は拡張子が `.xml`/`.rels` の part だけを調べる。python-pptx は content type で XML part を読む。
  エンティティ解決は無効なので実害は無い。

## 分類の食い違い（ADR の表 10 枚と、記録した分類 4 枚）
6 枚とも、デモがソース上で実際に契約外のオプションを使っている。ハーネスは正しく、ADR の表が誤り
（ADR 自身の表では「記録した分類が正」）。

| スライド | 契約外のオプション | 判定 |
| --- | --- | --- |
| text 01 | `slide.bkgd`/`slide.color`（`demo_text.mjs:33-34`）、`charSpacing`（:42）、`isTextBox`（:45）、`subscript`/`superscript`（:71, 73） | 本物。`bkgd` の拒否は M1 unit 6 の note で決定済み |
| text 02 | `strike`（:133）、`highlight`（:162）、`underline.color` | 本物（ただし ADR の dump 列挙は strike を比較対象に含む） |
| text 03 | `bullet.numberStartAt`（:285）、`softBreakBefore`（:307） | 本物。`numberStartAt` の拒否は M1 unit 7 の note で決定済み |
| image 02 | `slide.addText.border`（`BASE_CODE_OPTS` 経由、`enums.mjs:38`） | 本物 |
| image 03 | `pres.shapes`（`demo_image.mjs:256` ほか。ours は `ShapeType` だけ） | 本物 |
| image 05 | `slide.addText.border`（`BASE_CODE_OPTS` 経由） | 本物 |

text 04 と shape 01/02 は ADR どおり M1 外。ADR の表の修正か M1 の拡張かは owner の判断（PR の Open question 1）。

## 確認して問題が無かったもの
- setup: 同じコードで両ライブラリに適用。M1 モジュールは `createMasterSlides` を呼ばない。時計と乱数は同じ固定値。
- 照合: harness id は呼び出し順。autoPage は `N.k`。分母は upstream 出力の全 7 モジュール 81 枚。
- 分類: `milestoneOf` が contracts と milestones から計算しており、手で選んでいない。
- 安全: `python3 -I` で実行。`resolve_entities=False`、DTD を拒否。`pptxgenjs` は `4.0.1` の exact pin（lock も 4.0.1）。
- CI: `ci.yml` の差分はジョブの追加（+32 -0）だけ。`--check` は不一致で `exitCode=1`。
  npm と pip の取得は既存の `pptx-node` と同じ扱い。`pptx-pptxgenjs` は緑。
- 干渉: #948 が contracts と ADR-0037 を触る（m1）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
