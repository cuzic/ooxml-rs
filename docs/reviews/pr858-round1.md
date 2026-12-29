# PR #858 レビュー（Opus, round 1）

対象: loop-du2 @ e6af025de8847ab39a6ce0bd3b2ccbcae01be95d

## 結論（先に）
単位換算・既定値・LANDSCAPE・色・`__proto__`・schema 検証は上流（`~/ref/docx-9.21.0`）と一致し、手書き変異 10 個中 9 個がテストで落ちた（残る 1 個は等価変異）。
ただし、上流の定数で書くと契約外の値が黙って消える穴（M1）、上流ではページ番号フィールドになる文字列がそのまま本文になる誤り（M2）、
上流の行番号の引用がほぼ全部ずれていて受け入れ基準 2 を満たさないこと（M3）がある。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: 公開している enum に上流のメンバーが無く、`AlignmentType.START` などが `undefined` になって黙って捨てられる
- 根拠: `index.mjs` は `ENUMS`（plan にある値だけ）をそのまま `AlignmentType` `LineRuleType` `SectionType` として export している。
  上流の `alignment.ts` には `START` `END` `MEDIUM_KASHIDA` `NUM_TAB` `HIGH_KASHIDA` `LOW_KASHIDA` `THAI_DISTRIBUTE`、
  `spacing.ts:25` に `EXACTLY`、`section-type.ts` に `NEXT_COLUMN` がある。上流のコードをそのまま動かすと値が `undefined` になり、
  `options()` が `undefined` を落とすので拒否されない。プローブの結果:
  - `new Paragraph({ text: 'x', alignment: AlignmentType.START })` → `jc` 無しで `Ok`
  - `spacing: { line: 240, lineRule: LineRuleType.EXACTLY }` → `{ line: 240 }` で `Ok`。auto の 240 は 1 行なので、別の行間になる
  - `properties: { type: SectionType.NEXT_COLUMN }` → `type` 無しで `Ok`（nextPage になる）
  ADR の du2 note は、これらを「upstream が受け付けるがこちらは拒否する」と書いているが、定数で書いた場合は拒否されない。基準 4 にも反する。
- 修正案: 上流の enum を全メンバーのまま export し（`ENUMS` は plan で受け付ける値の表として別に残す）、plan に無い値は今の文字列と同じく
  `UNSUPPORTED_OPTION` で拒否する。テストは export した定数を使って書く（`AlignmentType.START`、`LineRuleType.EXACTLY`、`SectionType.NEXT_COLUMN`、
  `HighlightColor` と `UnderlineType` も上流の表と突き合わせる）。

### M2（Major）: `TextRun` の `children` にある `"CURRENT"` `"TOTAL_PAGES"` `"TOTAL_PAGES_IN_SECTION"` `"SECTION"` が、本文の文字として出力される
- 根拠: 上流の `run.ts:221-239` は、文字列の子を `pageNumberFieldOf`（`run.ts:141-154`）に通し、`PageNumber` の値ならフィールド
  （begin/PAGE 等/separate/end）として書く。PR の `textRun()` は文字列の子をすべて `{kind:'run', text}` にする。
  `new TextRun({ children: ['Page ', 'CURRENT'] })` → `[{run "Page "}, {run "CURRENT"}]` で `Ok`（プローブで確認）。
  上流のページ番号が「CURRENT」という文字になり、`Ok` のまま結果が誤る。PageNumber は M1 の範囲（ヘッダー・フッター）なので、利用者が書く可能性は高い。
- 修正案: 対応する unit が入るまでは、この 4 つの文字列を `UNSUPPORTED_OPTION`（`children[i]`）で拒否し、テストを足す。known differences にも書く。

### M3（Major）: 規則に付けた上流の `src/<file>:<line>` が、ほとんど別の行を指している（受け入れ基準 2、du-common「JS side」）
- 根拠: `~/ref/docx-9.21.0/src` と照合した。正しいのは `convenience-functions.ts:30,47`、`values.ts:245`、`values.ts:373-381` 付近、`file.ts:230-232` だけ。主なずれ:
  - `section-properties.ts:101-128`（既定値）→ 型定義。既定値は `:161-194`、constructor の分割代入は `:256-285`。`176-178`（type）→ 実際は `:309-311`、`197-199`（titlePage）→ `:334-335`
  - `page-size.ts:18-24`（A4）、`:37-38`（LANDSCAPE）→ `PageOrientation` の定義と型。入れ替えは `createPageSize`（`:105` 付近の `orientation === PageOrientation.LANDSCAPE ? heightTwips : widthTwips`）
  - `page-margin.ts:23-33` → 型定義。signed/unsigned の区別は `createPageMargin` の本体
  - `paragraph.ts:76-82,95-97,99-107` → 型と doc コメント。実際は `:124-154`
  - `run.ts:127-133,177` → `PageNumber` 定数と `pageNumberFieldOf`。`break` は `:200-204`、`children`/`text` は `:206-249`
  - `paragraph/properties.ts:130-134`（style が勝つ）→ numbering の型。実際は `:410-414`
  - `run/properties.ts:117-228`、`:195` → 型定義。constructor は `:288-400`、`color` の truthy は `:365`
  - `spacing.ts:23-34`、`indent.ts:21-33` → enum と型。本体は `spacing.ts:93-104`（`wholeNumber`）、`indent.ts` の `createIndent`
  - `values.ts:25-29`（decimalNumber）→ 型。実際は `:99-104`。`:221-223`（パターン）→ `uCharHexNumber`。`:264-270` → `parseUniversalMeasure` の末尾
  - `run-fonts.ts:17-28`、`underline.ts:27-28`、`break.ts:21-26`、`empty-children.ts:207-211`、`core-properties/properties.ts:64-71` も型・XSD コメント・別の定義を指す
  挙動はおおむね上流どおりだが、引用で確かめられないので、規則の根拠として使えない。
- 修正案: すべての引用を `~/ref/docx-9.21.0/src` の実際の行に直す（コードとテスト名の両方）。

### m1（Minor）: `spacing.before/after` の負の値が JS を通り、plan が `plan.schema.json` に合わない
- 根拠: `spacing: { before: -20 }` → `{ before: -20 }` で `Ok`（プローブ）。schema の `Spacing.before/after` は `Number_0_31680` で、
  上流の XSD コメント（`spacing.ts` の `CT_Spacing`）でも `ST_TwipsMeasure`（符号なし）。ADR の note はこれらを signed と書いている。
  Rust が `ValueOutOfRange` で拒否するので出力は壊れないが、note と schema が食い違っている。
- 修正案: before/after は他の符号なしの値と同じく JS で `INVALID_VALUE` にし、note を直す（`line` は上流 signed、plan 0..。今のままでよい）。

### m2（Minor）: `toPlan` が内部の記録をそのまま返し、戻り値を書き換えると次の `toPlan` が変わる
- 根拠: `const p = toPlan(d, c); p.sections[0].page.w = 1; toPlan(d, c).sections[0].page.w` → `1`。同じ `TextRun` を複数の段落に入れると inline オブジェクトも共有される。
- 修正案: `toPlan` で `structuredClone` する。

### m3（Minor）: section properties の拒否の `option` に `sections[0].` が付かない
- 根拠: `children` と `headers` は `sections[0].…` なのに、`sectionProperties` は prefix が `'properties.'` なので `properties.page.margin.left` になる（テストもその値を検査）。
- 修正案: prefix を `sections[0].properties.` にする。

### m4（Minor）: 上流が受け付けるのに拒否する値が known differences に無い
- 根拠: `creator: null` / `lastModifiedBy: null`（上流は `file.ts:230-232` の `??` で `"Un-named"`）、`break: true`・`break: "2"`（上流は `i < options.break` の比較で 1 回・2 回）、
  `underline: true`（上流は SINGLE）、`orientation: null`、`bold: null`。どれも安全側の拒否。
- 修正案: 受け付けて上流どおりにするか、note の known differences に足す。

### m5（Minor）: `packages/docx` のテストと `--check` が CI で走らない
- 根拠: `.github/workflows/ci.yml` に `packages/docx` が無い。du3 の仕様で入る予定なので、それまでは表の鮮度が守られない。
- 修正案: du3 で入れる（この PR では不要）。

### n1（nit）: 符号なしの余白に `-0.01pt` を渡すと 0 として通る
- 根拠: 丸めてから `n >= 0` を見るため、`roundAway(-0.2)` が `-0` になって通る。上流の `positiveUniversalMeasureValue`（`values.ts:345-351`）は、丸める前の値が負なら throw する。
- 修正案: 丸める前の値で符号を見る。

## 検証したこと
- `node --test packages/docx/test/docxjs-*.test.mjs`: 17/17 pass。`node scripts/gen-contracts.mjs --check`: ok。
- 手書き変異（LANDSCAPE の入れ替えを外す、四捨五入を `Math.round` にする、prototype の検査を外す、header 708→720、符号の検査を外す、
  style が勝つ規則を外す、hps を常に有効にする、color の truthy を `!== undefined` にする、children が勝つ規則を外す）: 9 個ともテストで落ちた。
  `options()` の `undefined` の除去を外す変異は残った（後段がすべて `undefined` を見ているので等価）。
- `__proto__`: JSON 由来の own key は `UNSUPPORTED_OPTION`、リテラルの `{__proto__: …}` は prototype の検査で `INVALID_VALUE`。結果のオブジェクトは null-prototype。問題なし。
- オプションを読む時点: すべてコンストラクタで正規化して記録し、後で元のオブジェクトを読まない（上流も Paragraph/Run の木はコンストラクタで作る）。問題なし。
- この PR は Rust に触れないので cargo は回していない。CI の Rust ジョブは緑。
- 干渉: 同じファイルに触れる open PR は無い（#857 は ooxml-docx の reader）。

## 判定
converged: no（Blocker 0 / Major 3 / Minor 5 / nit 1）
