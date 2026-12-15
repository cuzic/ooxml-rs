# PR #590 レビュー（Opus, round 1）

対象: docs/xlsx-compat-table-tsapi @ 872d8ad4c13c5484009dc126fc3134d5a8bc71a2

## 結論（先に）
TypeScript compiler API への置き換えは、pr586-round1 の m1 の 4 つの書き方と n1 を直している。README の差分はどれも TypeScript の公開判定と一致する（tsc で確認）。
m2 の形式照合テストは循環していない。各形式の読み取り分岐を 1 つずつ外すと、どの変異でも落ちる。
typescript は devDependencies だけに入り、tarball には入らない。converged: yes。残りは Minor 2 と nit 1。

## 前ラウンドの解消状況
（#586 round 1 の指摘のうち、この PR の対象）
- m1: 解消。型引数の中の `{` と改行区切りは `object constraint and newline separators`、`declare module` は `ambient module`、export していない class の再公開と継承は `re-export and inheritance` のテストで確かめている。ambient module の走査を消す変異と、static メンバーの列挙を消す変異は、どちらもテストで落ちる。
- m2: 解消。`test/read-formats.test.mjs` が adapter の `write()` で 23 種類の入力を作り、`read()` で A2=42 を読み戻す。さらに形式の集合を `readFormats` と照合する。
- n1: 解消。`export declare const enum E { A }` は `exceljs-entry.d.ts:1: Unsupported export E` で止まる（テストあり）。

## 確認したこと
- `--check` は 3 回とも成功し、差分は出ない（決定的）。`compat-table.test.mjs` の 13 件と `read-formats.test.mjs` は手元で通る。Wasm は、ooxml-xlsx-wasm と `packages/xlsx/src` に差分の無い別ビルドの成果物を使った。
- 形式照合が循環していないこと: `src/sheetjs.js` で次の分岐を 1 つずつ無効にした。どの変異でもテストが落ちる。CSV の判定に流れて A2=42 になってしまう形式は無い。
  - readText の DIF、SYLK、ETH、RTF、HTML
  - read の early BIFF、DBF、WK3、XLSB アーカイブ、ODS、複合文書
- README の差分: 新しく載った名前は、node（`--module nodenext`）と browser（`--moduleResolution bundler`）の両方で、tsc が import できると判定する。`WorksheetMergeEndpoints`、`WorksheetImageModelAnchor`、`CsvRowCallback`、`TableDifferentialFormats`、`UtilityWorksheet`、`CFB.utils` で確かめた。`exceljs.d.ts` には export 宣言が無いので、トップレベルの宣言はすべて暗黙に公開される。
- 表から消えた `NodeXlsx`、`StreamingEventEmitter`、`LoadedDocumentProperties` は、どちらの条件でも TS2614 または TS2724 になり、公開されていない。`NodeXlsx` のメンバーとオプションは `Workbook.xlsx` の行（Node 節 346, 425–430 行）に残っている。`on()`/`once()` は継承先の 3 つの reader に載っている。消えた API は無い。
- `npm pack --dry-run` は 73 ファイル。node_modules、typescript、生成器、テストは含まない。`dependencies` は変わっていない。
- CI: `--check` を回すのは `ci-node.sh`（xlsx-node ジョブ）だけで、生成の前に `npm install --include=dev` を実行している。ほかに生成器を呼ぶジョブは無い。
- 他の PR との干渉: #593 は `ci-browser.sh` で `dependencies` だけを比べる。devDependencies の追加とは衝突しない。

## Findings

### m1（Minor）: 4 つの入口を手で書いていて、package.json の `exports` から引いていない
- 根拠: `generate-compat-table.mjs:21` が `['exceljs-entry', 'exceljs-node-entry', 'sheetjs-browser', 'sheetjs-node']` を直に並べている。節の割り当ても `section()` に手で書いている。今の対応は `exports` の `import.node.types` と `import.types` に一致する（上の tsc で確認）。ただし `exports` の types を付け替えても、`--check` もテストも落ちない。
- 修正案: `package.json` の `exports[entry].import.types` と `exports[entry].import.node.types` から入口を読む。それが重いなら、両者の一致を確かめるアサーションを 1 つ足す。

### m2（Minor）: 再公開先の d.ts に書いた `declare global` が黙って表から落ちる
- 根拠: `src/exceljs.d.ts` の末尾に `declare global { function globalFn(): void; }` を足しても、`--check` は終了 0 で、表は変わらない。利用者の大域スコープに出る宣言なのに、載らず、エラーにもならない。生成器が見るのは構文の診断だけで、型の診断は見ない。ただし、未解決の基底型や解決できない `declare module` の augmentation は、xlsx-types ジョブの tsc（skipLibCheck なし）で落ちる。黙って抜けるのは、型として正しい `declare global` だけ。今の d.ts には無い。
- 修正案: 走査するソースファイル（既定ライブラリと外部ライブラリを除く）に `declare global`、またはモジュール augmentation があれば、`fail` で止める。

### n1（nit）: Book types 表が、公開されていない `LoadedDocumentProperties` を名前で載せている
- 根拠: README 763 行の `| Read result | \`LoadedDocumentProperties\` | \`xlsx\`, \`xlsb\` |`。この行は main からある。一方でこの PR は、同じ型を「単独の公開名ではない」として API 表から外した。利用者はこの名前を import できない（TS2724）。
- 修正案: 公開されていない型では、bookType の値を継承先の公開型（`Workbook` など）の名前で出すか、行の説明に「内部の型名」と書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
