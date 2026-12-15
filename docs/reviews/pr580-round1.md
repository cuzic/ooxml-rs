# PR #580 レビュー（Opus, round 1）

対象: docs/xlsx-compat-table @ 5a54025d54f64782baf53b2edbf41499b2f24305

## 結論（先に）
生成は決定的で、`--check` は表の行の削除と契約へのオプション追加を検出し、`test/ci-node.sh` 経由で CI の
「XLSX package tests」ジョブから呼ばれている。触ったファイルは許可された 3 つだけ。
ただし表の互換性の記述に誤りが 1 つある（未知キーの拒否コードを一律 `UNSUPPORTED_OPTIONS` と書いている）。
また、API 表が公開面の大きな部分（データプロパティと Node 用の宣言）を載せておらず、そこが変わっても `--check` は検出しない。
converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（問題なし）
- 決定性: `node generate-compat-table.mjs` を再実行しても README に差分は出ない。入力はリポジトリ内のモジュールと d.ts だけで、外部の入力は読まない。
- 変異 1: README の `Workbook.xlsx.load` 行を削除 → `--check` が rc=1。
- 変異 2: `workbookLoadSettings.fields` に `extraOption` を追加 → rc=1。
- CI: `.github/workflows/ci.yml:80` が `bash packages/xlsx/test/ci-node.sh` を実行する。この head で該当ジョブは pass。
- 干渉: open PR #579 も `packages/xlsx/README.md` を変更するが、生成区間の外の別ハンク。

## Findings

### M1（Major）: 表の冒頭で「未対応オプションは `UNSUPPORTED_OPTIONS` で拒否される」と書いているが、多くの契約は未知キーを `INVALID_VALUE` で拒否する
- 根拠: `generate-compat-table.mjs:172` は、全体の説明として一律に `Unsupported options are rejected with \`UNSUPPORTED_OPTIONS\`` と出力する。
  一方、`exceljs-option-contracts.mjs` には `ownKeysCode: 'INVALID_VALUE'` の契約が 17 個ある（`sheetjs-option-contracts.mjs` には `INVALID_VALUE` が 4 個、`UNSUPPORTED_STRUCTURE` が 4 個）。
  例として `src/exceljs-options.generated.js:1022-1025` の `conditionalFormattingSettings` は、未知キーで `failure("INVALID_VALUE", …)` を投げる。
  このため `ws.addConditionalFormatting({ ref, rules, foo: 1 })` は、表の説明と違って `INVALID_VALUE` で失敗する。
  さらに「Explicit errors」列は `ownKeysCode` と `field.code` を明示したものだけを拾う（`:101-102`）。
  既定の `UNSUPPORTED_OPTIONS` を投げる契約（`workbookLoadSettings` など、生成コード `:2135`）は `—` になる。
  読者は、各契約が未知キーをどのコードで拒否するかを表から判断できない。
  移行する利用者がエラーコードで分岐する場合、これは互換性について誤った主張になる。
- 修正案: 契約ごとに未知キーのコード（`ownKeysCode ?? 'UNSUPPORTED_OPTIONS'`。`ownKeysError` や `descriptorFields` のように未知キーを検査する契約に限る）を別の列で出す。冒頭の一律の文は削るか「既定は」に弱める。

### M2（Major）: API 表がデータプロパティと Node 用の宣言を載せておらず、そこが変わっても `--check` で検出できない
- 根拠: `declarations()` は、メソッド（`name(`）と `get`/`set` アクセサしか集めない（`:69-75`）。
  そのため `Workbook.worksheets`、`nextId`、`definedNames`、`media`、`Worksheet.name`、`id`、`rowCount`、`workbook` などの
  `readonly x: T` / `x: T` 形式の公開プロパティが表に 1 つも出ない。`worksheets` と worksheet ID は、ADR-0021 の最初のプロファイルの中心となる API である。
  また入力は `src/exceljs.d.ts` と `src/sheetjs.d.ts` だけである。`package.json` の `exports` が Node で解決する
  `exceljs-node.d.ts`（`xlsx.readFile`/`writeFile`、`csv.readFile`/`writeFile`、`stream.xlsx.*`）が載っていない。
  ADR-0021 の Post-acceptance notes（PR #576）は、ExcelJS 入口の範囲に「Node `readFile`/`writeFile`, streaming reader and writer」を明記している。
  契約の表には `streamingWorkbookReaderSettings` などの行があるのに、それを使う API の行が無く、表の中でも整合しない。
  プローブ: `src/exceljs-node.d.ts` に `readFile2(...)` を追加しても `--check` は rc=0。
  「published table of supported APIs」（ADR の決定 2）として、実際より狭い対応範囲を示している。
- 修正案: クラス・interface のプロパティ行を集める。`exports` の types（`exceljs-node.d.ts`、`sheetjs-node.d.ts`、`sheetjs-browser.d.ts`）も入力にして、Node 専用の名前に印を付ける。入力を増やすことが Issue #578 のスコープを越えると判断する場合は、Open questions に戻す。

### m1（Minor）: SheetJS の Read 行が、効果の無いキーを効果のあるキーと区別せずに載せている
- 根拠: `formats()` の Read 行（`:120-121`）は `keys(options)` だけを出力する。XLSX/XLSB の `password`、`raw`、`PRN`、`FS`、`UTC` は、
  契約の `referenceNote` が「Accepted, any value. No effect」であるにもかかわらず、通常のキーと同じ並びに出る。
  書き込み側は「Write (no effect)」として分けているので、扱いが非対称になっている。
  `password` が並んでいると、暗号化 XLSX の読み込みに対応していると読める。
- 修正案: `referenceNote` が `No effect` で始まるキーを、別の行か印で分ける。

### m2（Minor）: CSV/HTML/ODS/FODS/SYLK などの読み込みに Read 行が無い
- 根拠: `readOptionsByFormat` にある 6 形式しか Read 行に出ない。そのほかの形式は「Read result」の bookType で間接的に示されるだけになっている。PR 本文の Open questions で既に認識されている。
- 修正案: follow-up で契約側に形式別の読み込み一覧を持たせる（このPRでは不要）。

### n1（nit）: 分類が名前の規約に依存している
- 根拠: `XmlWorkbookFormat` を名前で特別扱いしている（`:129`）。また `WriteOptions` で終わらない interface を一律「Read result」にしている（`:125`）。宣言の命名が変わると、黙って誤った分類になる。
- 修正案: 想定外の bookType 宣言があれば例外にする。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）
