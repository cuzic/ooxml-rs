# PR #586 レビュー（Opus, round 1）

対象: docs/xlsx-compat-table-hardening @ af7b868623a0a1f5c07376bd47859f4f36a22c10

## 結論（先に）
Issue #584 の 5 つの書き方は、表に載るか、ファイル名と行番号付きのエラーで止まる。コメントと文字列は位置を保ったままマスクされる。新しい Read 13 行は、`src/sheetjs.js` の `read()` / `readText()` の分岐と、Rust の `XML_WORKBOOK_TYPES`（xlsx/xlsm/xlam）にすべて対応していた。CI は全緑。
残りの穴は、Issue に列挙されていない d.ts の書き方で黙って誤った行が出ること（m1）と、形式の一覧が手書きのままであること（m2）。どちらも今の README の正しさには影響しない。
converged: yes。

## 前ラウンドの解消状況
round 1 のため対象なし。#580 からの持ち越しは次のとおり。
- pr580-round2 m1（未解釈の宣言を黙って飛ばす）: Issue の 5 形式については解消（プローブで確認）。残りの穴は m1 に書いた。
- pr580-round1 m2（全形式の Read 行）: 解消。Read 13 行を追加し、内容は read の分岐と一致した。

## 確認したこと
- 形式の照合: `read()` では、ZIP で `content.xml` があれば ODS とし、`readText` の `openDocument` 経路で読む（`isFodsText` は `document-content` にも一致する）。テキストは RTF、HTML/XLML/DIF/SYLK/ETH/FODS、区切り文字の順で `readText` に渡る。`readText` は `spreadsheetMl` / `openDocument` / `plain` のどれかを選ぶ。どれにも当たらなければ XLSX 経路に進み、Rust 側で受け付ける content type は xlsx/xlsm/xlam だけ（xltx/xltm は載っていない。表にも無いので一致）。各行のキーは `textReadSettingsKeys`（生成物）と一致した。
- d.ts のプローブ（一時ディレクトリにテストと同じ構成を作って実行）: 次は正しく表に載った。オーバーロード、index signature（読み飛ばし）、getter/setter、`foo?()`、`readonly string[]`、`<U = (x) => string>` を持つ generic、プロパティとしての関数型、テンプレートリテラル内の `(`、`'http://x('`、コメント中のアポストロフィ。次は file:line 付きで止まった。call signature、`protected`/`private`、`export { a, b }`、`export * as ns`、`export type { A } from`、`export default function`、`export abstract class`、namespace 内の `class` と `export interface`。
- 変異: `Unsupported export` の fail を外すと 2 件、`Unsupported member` の fail を `continue` にすると 1 件のテストが落ちた。
- 決定性: 行の順は `readFormats` のキーの順と `Map` の挿入順で決まり、実行ごとに変わらない。
- スコープ: 触ったファイルは許可された範囲（`test/ci-node.sh` は `test/**` に含まれる）。
- 他 PR: #588 も `packages/xlsx/README.md` に触るが、生成された領域の外。

## Findings

### m1（Minor）: Issue に無い d.ts の書き方で、エラーにならずに誤った行が出る
- 根拠（いずれも終了コード 0）:
  - `export interface Foo<T extends { a: 1 }> { realMember(): void; other: string; }` を渡すと `Foo properties | a` が出て、`realMember()` と `other` が消える。原因は、ブロックの正規表現 `[^{;]*\{` が型引数の中の `{` を本体の始まりと見ること。`export class Bar extends Base<{ x: 1 }> { realMethod(): void; }` でも同じで、`Bar properties | x` が出て `realMethod()` が消える。
  - セミコロンを省き、改行だけで区切ったメンバー（`a: string\n  b(): void`。TS では正しい書き方）を渡すと、field 正規表現（`s` フラグ付き）が `b(): void` を `a` の型に取り込み、`b()` が消える。
  - `declare module 'x' { export function hidden(): void; }` を渡すと、`hidden` がトップレベルの `function` として載る。`declare module` 自体はエラーにならない。
  - `declare class Hid { m(): void; }` と `export { Hid };` を渡すと、`export | Hid` だけが載り、`m()` は黙って落ちる（export されていないブロックはメンバーを見ないため）。
- 今の d.ts にはどの書き方も無いので、README は正しい。ただし「黙って成功しない」という #584 の趣旨から外れる。
- 修正案: ブロックの頭で `<>` と `{}` の深さを数えて本体の `{` を探すか、頭に `{` を含む型引数や `extends` があれば fail する。深さ 0 のフィールドの型に改行が入っていたら fail する。`declare module` と `declare global` は fail にする。export されていないブロックを `export { X }` で出す場合は、メンバーも展開するか fail する。

### m2（Minor）: `readFormats` は手書きの一覧で、read の分岐と機械的に結び付いていない
- 根拠: `sheetjs-option-contracts.mjs` の `readFormats` は手で列挙している。テスト（`compat-table.test.mjs` の最後のテスト）も同じ一覧を書き写して比べているだけ。`src/sheetjs.js` の `read()` に新しい形式の分岐が増えても、`--check` とテストは落ちない。
- Issue が求めたのは「照合して一致させる」までで、今の一覧は一致している。そのため Minor とする。
- 修正案（follow-up）: 形式ごとに小さな入力を `read()` に通し、`readFormats` の各形式が読めることを確かめる Node テストを足す。少なくとも、`read()` の分岐を変えたら `readFormats` も直すよう、`read()` の側にコメントを置く。

### n1（nit）: `export declare const enum E { A }` のエラー文言が分かりにくい
- 根拠: `exceljs-entry.d.ts:1: Unsupported member of enum`。`const enum` を名前 `enum` の const と読んでいる。止まることは正しい。
- 修正案: named の正規表現で `const enum` を除外し、`Unsupported export` で止める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
