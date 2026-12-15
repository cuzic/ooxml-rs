# PR #580 レビュー（Opus, round 2）

対象: docs/xlsx-compat-table @ b365fddc2b6b70ac3db5c99c0b8694c017a5503b

## 結論（先に）
round 1 の M1・M2・m1・n1 は挙動で解消を確認した。拒否コードは契約ごとの列になり、生成された検証関数と 1 件も食い違わない。
API 表にはプロパティと Node 入口の d.ts が入り、Node の d.ts にメソッドを足すと `--check` が失敗する。
新しい Blocker/Major は見つからなかった。残りは、宣言の一部の書き方を黙って読み飛ばすという生成器の頑健性の Minor だけ。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`contractRows()` が `ownKeysError` / `variantOwnKeys` / `matchOptions && !partial` から未知キーの列を出す。
  プローブとして、README の全契約行（ExcelJS・SheetJS）の「Unknown key」列と `src/*-options.generated.js` の該当関数を照合した。
  `optionsMatch(` / `Reflect.ownKeys(...).some` / `indexOf(key) === -1` / `!Object.hasOwn(*Keys` の有無と、列が `—` かどうかは全行で一致した。
  README の `conditionalFormattingSettings` 行のコードを書き換えると `--check` は rc=1。
  `test/ci-node.sh` の追加テストは、pack したパッケージの README の行を読み、`addConditionalFormatting({ ..., extra: true })` が同じ `INVALID_VALUE` を投げることを確かめる。
  CI の「XLSX package tests」ジョブのログでも pass（`✔ conditional formatting rejects unknown keys with the documented code`）を確認した。
- M2: 解消。`Workbook properties`（`worksheets`、`nextId`、`definedNames`、`media` など）と `Worksheet properties`（`name`、`id`、`rowCount` など）が載っている。
  Node 節には `exceljs-node.d.ts` + `exceljs-node-entry.d.ts`、`sheetjs-node.d.ts` が入っている。
  変異（いずれも rc=1）: `exceljs-node.d.ts` の `NodeXlsx` に `readFile2()` を追加、`exceljs.d.ts` の `Worksheet` に `rowCount2` を追加、`sheetjs-node.d.ts` の `stream` に `to_csv2()` を追加。
- m1: 解消。`Read (no effect)` の行に `raw`、`password`、`PRN`、`FS`、`UTC` が分かれて出る。
- m2: 仕様どおり follow-up（PR 本文の Open questions に残っている）。
- n1: 解消。bookType を持つ宣言を読み・書きのどちらにも分類できないと、例外で止まる。
  プローブ: `export interface OrphanOpts { bookType: 'zzz' }` を足すと `Cannot classify bookType declaration OrphanOpts` で失敗する。

## 確認したこと（問題なし）
- 決定性: 生成を再実行しても README に差分は出ない。順序は `Map`/`Set` への挿入順、つまりソースの並びだけで決まる。
- 現在の d.ts で、メンバーとして拾えていない項目は index signature と mapped type の 6 件だけ（`[address: ...]: Cell` など）。これは API 名ではない。
- `ci-node.sh` は build の前に `--check` を回す。
- 干渉: open PR #579 も `packages/xlsx/README.md` に触るが、生成区間の外。

## Findings

### m1（Minor）: 生成器が一部の正当な宣言の書き方を黙って読み飛ばし、そこが変わっても `--check` は検出しない
- 根拠: `exceljs.d.ts` に次のどれを足しても `--check` は rc=0 で、表に出ない。
  - 型引数に括弧を含むメソッド: `sortBy<T extends (a: number) => void>(fn: T): void;`（`(?:<[^()]*>)?` に合わない）
  - `static of(): Worksheet;`
  - `export declare class Extra { ... }`
  - `export enum Mode { ... }`
  - `export { a as b } from ...`
  現在の d.ts はどれも使っていないので、今の表は正しい。将来この書き方が入ると、互換表から API が黙って落ちる。
  なお、行コメントや文字列リテラルの中の `(`（`// see foo(`、`readonly sep: '('`）は、`Unbalanced declaration parentheses` で失敗する。誤った表は出ないが、正当な d.ts で生成が止まる。
- 修正案: `splitMembers()` で、メソッドにもフィールドにもアクセサにも index signature にも当たらない項目を例外にする。トップレベルの `export` 行が既知の形に当たらないときも例外にする。行コメントは、括弧を数える前に除く。follow-up でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
