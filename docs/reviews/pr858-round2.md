# PR #858 レビュー（Opus, round 2）

対象: loop-du2 @ aa7448e1c7a6102c99ae831332069b98735dd522

## 結論（先に）
round 1 の M1–M3、m1–m4、n1 はすべて挙動で直っている（引用は 15 か所を上流と照合して一致）。
ただし、この PR で広げた `TextRun.break` に回数の上限が無く、`break: 1e9`（または `"1e9"`）でプロセスが
ヒープ不足で落ちる（M1）。plan の 16 MiB 上限より前に JS で止まるので、上限は JS に置く必要がある。
あわせて、Rust の `build` が 1 段落・1 本文の要素数に対して二乗の時間がかかることを見つけた（main 由来、この PR の外。Issue にする）。converged: no。

## 前ラウンドの解消状況
- M1 解消: `AlignmentType.START/END/…`、`LineRuleType.EXACTLY`、`SectionType.NEXT_COLUMN` はすべて `UNSUPPORTED_OPTION`（option 付き）。
  plan にある値はすべて通り、`ENUMS` から `NOT_IN_PLAN` を除いた集合は `plan.schema.json` の `Jc` `LineRule` `SectionType` `Underline` `Highlight` `Orient` と一致。
  `UnderlineType`・`HighlightColor`・`HeadingLevel`・`PageOrientation` も上流の表と全メンバー一致。黙って落ちる経路は見つからなかった。
- M2 解消: `children: ['Page ', 'CURRENT']` → `UNSUPPORTED_OPTION at TextRun.children[1]`。`text: 'CURRENT'`、`new Paragraph('CURRENT')` は上流どおり本文。
- M3 解消: `alignment.ts:45-70`、`spacing.ts:23-30`/`93-104`、`values.ts:99-104`/`123`/`140-146`/`227-229`/`345-351`、`run.ts:129-154`/`200-204`/`206,247`、
  `run-fonts.ts:94-106`、`underline.ts:121-124`、`run/properties.ts:288`/`365`、`paragraph/properties.ts:407-414`、`break.ts:65-70`、`page-size.ts:122-133`、
  `file.ts:230-232` を照合し、すべて引用どおりの挙動を指している。
- m1 解消: `spacing.before: -20` → `INVALID_VALUE`。
- m2 解消: `toPlan` の戻り値を書き換えても次の `toPlan` は 11906 のまま。
- m3 解消: `sections[0].properties.page.margin.left`。
- m4 解消: `creator: null`/`title: null` → `Un-named`/省略（上流 `file.ts:230-232` の `??` と core-properties の truthy に一致）、`break: true`→1、`"2"`→2、
  `" 3 "`→3、`1.5`→2、`""`/`-1`→0（いずれも上流の `i < options.break` と同じ）、`underline: true`→single（上流は `true.type` が undefined で SINGLE）、
  `orientation: null`→portrait（上流は `w:orient` を書かず縦）。`bold: null` の拒否は note にある。
- n1 解消: `"-0.01pt"` → `INVALID_VALUE`。`-0` は 0、`-0.5`（floor で -1）は拒否で上流どおり。

## Findings

### M1（Major）: `TextRun.break` の回数に上限が無く、`break: 1e9` で Node がヒープ不足で異常終了する
- 根拠: `normalize.mjs` の `textRun()` は `Number(o.break)` が有限なら、その回数だけ `{kind:'break'}` を作る。
  プローブ: `new TextRun({text:'a', break: 1e7})` → 1.4 秒・655 MB。`break: 1e9`（`--max-old-space-size=1024`）→ `catch` できない
  "heap out of memory" でプロセスが落ちる。`"1e9"` の文字列も同じ。例外ではないので、呼び出し側は `DocxJSCompatError` で拾えない。
  plan の 16 MiB 上限は plan を作ったあとにしか効かず、そこまで到達しない。1 つの break は plan で 31 バイト以上なので、
  541,187 回を超える `break` はどのみち `PlanTooLarge` になる（上流も同じループで落ちるが、こちらは結果が必ず拒否と分かっている）。
- どこで止めるか: **JS**。plan に回数の欄は無く（`{"kind":"break","type":"line"}` を回数分並べる）、Rust に届くのは 16 MiB 以内の plan だけなので、
  Rust 側に `break` 専用の上限は要らない（Rust の時間の問題は下の「範囲外」を参照）。
- 修正案: ループの前で `n` が上限（例: `Math.floor(16 MiB / 31)`、または ADR に書く小さい固定値）を超えたら拒否する（`break` を option にした `INVALID_VALUE`、
  または Packer と同じ `PlanTooLarge` 相当。どちらにするかは note に書く）。`break: 1e9` と `"1e9"` のテストを足す。

### m1（Minor）: 空文字の `creator` / `title` などが core.xml に空要素として書かれる（上流は書かない）
- 根拠: 上流は `creator: ""` が `??` を素通りし、core-properties の `if (options.creator)`（`properties.ts:182-203`）で省略される。
  PR は `text()` を通して `props.creator = ""` にし、Rust の `Props::assigned()` は `Some("")` を書く。`Ok` のまま core.xml が `<dc:creator></dc:creator>` を持つ。
  round 1 からある差だが、m4 で null を上流どおりにしたので揃えておくのがよい。
- 修正案: `title` `subject` `keywords` `description` `creator` `lastModifiedBy` の `""` は省略する（creator/lastModifiedBy は `""` のとき要素なし）。

### nit n1: export した enum オブジェクトが凍結されておらず、書き換えると `enumValue` の許容値が増える
- 根拠: `AlignmentType.FOO = 'weird'` のあと `alignment: 'weird'` が `Ok`（`jc: 'weird'`）。Rust が `InvalidPlan` で拒否するので出力は壊れない。
- 修正案: `ENUMS` の各値を `Object.freeze` するか、`enumValue` の許容値をモジュール読み込み時に固定する。

## 範囲外（Issue にする。この PR の判定には入れない）
- `ooxml-docx-wasm::build` が要素数に対して二乗の時間がかかる（main 由来、#846 の Rust 側）。release ビルドでの計測:
  1 段落の break 5k/10k/20k → 3.4 s / 13.8 s / 70.5 s、run 5k/10k → 5.8 s / 30.3 s、tab 5k/10k → 11.2 s / 41.2 s、1 要素の段落 5k → 39.2 s。
  16 MiB 上限ぎりぎりの break 541k 個は 4 分半で終わらず止めた（RSS 1.08 GB、外挿で数時間）。plan のバイト上限では時間を抑えられないので、
  Rust 側で挿入を線形にするか、要素数の上限を `build` に置く必要がある。この PR の M1 は JS の上限で直るが、Packer（du3）が入る前に直したい。

## 検証したこと
- `node --test packages/docx/test/docxjs-*.test.mjs`: 22/22 pass。`node scripts/gen-contracts.mjs --check`: ok。
- 上のプローブ（enum 全メンバー、null 系、break の各型、underline、ページ番号文字列、符号、path、toPlan のコピー）はスクラッチのスクリプトで実行。
- Rust の計測は `crates/ooxml-docx-wasm/tests/` に一時ファイルを置いて `cargo test --release -p ooxml-docx-wasm` で回し、消した（コミットしていない）。
- 干渉: `packages/docx` に触れる open PR はこの PR だけ。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）
