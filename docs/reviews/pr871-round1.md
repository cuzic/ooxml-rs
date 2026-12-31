# PR #871 レビュー（Opus, round 1）

対象: loop-du3 @ adf86faf5af4b3f9aa3f435d8a9159c2d973429a

## 結論（先に）
実行時の挙動は正しい。node と browser の両エントリが正しい Wasm を読み、`npm pack` の tarball に必要なファイルが入り、
Rust の拒否は `{code, path, message}` 付きの Error になり、拒否のあとも次の呼び出しは成功する。
e2e は python-docx で中身を読み戻しており、手で入れた変異（bold を落とす、`created` を固定・欠落させる）で落ちる。
ただし型定義は実装と一致していない。`@types/node` がある環境では `Packer.toBuffer` の戻り値が `any` になり、
型を検査するテストも無い（pptx の対応物にはある）。converged: no。

## 前ラウンドの解消状況
round 1 なので無し。

## Findings

### M1（Major）: `docxjs.d.ts` が実装と合わず、型を検査するテストも無い
- 根拠:
  - `src/docxjs.d.ts:76` の `NodeBuffer` は、`@types/node`（22.20.8）がある環境では `any` に解決される。
    TypeScript 5.9.3 と 7.0.2 で、`--module nodenext --types node` を付けて次の 2 行を検査した。
    `const s: string = await Packer.toBuffer(doc); b.nonexistent();` がどちらもエラー無しで通った。
    `@types/node` が無い環境では正しく `Uint8Array` になる。つまり、Node の TS 利用者のほぼ全員で、戻り値の型検査が効かない。
  - `Document`、`Paragraph`、`TextRun`、`Tab`、`PageBreak` はインスタンス型が空で、構造的に区別されない。
    そのため `Packer.toBuffer(new Paragraph('x'))` が型検査を通る（`@ts-expect-error` が unused になる）。
    実行時は `TypeError: Cannot read properties of undefined (reading 'blocks')` になる。
  - `test/ci-node.sh` に tsc の段が無い。pptx（`packages/pptx/test/ci-node.sh` の `imports.mts`）には
    nodenext と bundler の 2 通りの tsc 検査がある。d.ts は CI のどこでも検査されていない。
- 修正案:
  - `docxjs-node.d.ts` で `toBuffer` を `Promise<Buffer>` にする（`import type { Buffer } from 'node:buffer'`）。
    browser 側の `docxjs.d.ts` は `Promise<Uint8Array>` にし、条件型は使わない。
  - 各クラスに `private` のブランドを付ける。
  - pptx に倣って `imports.mts` を作り、nodenext と bundler の両方で tsc にかける。中には正例と `@ts-expect-error` の負例
    （Paragraph を Document として渡す、`prettify` を渡す、Node での `toBuffer` の戻り値に `Buffer` のメソッドを使う）を入れる。
    TypeScript は lockfile で固定した devDependency にする。

### m1（Minor）: ADR の note がコードと食い違う
- 根拠: `docs/adr/0038-docxjs-compatible-api.md:775` には「`prettify` と `overrides` は ignored」とある。
  実装（`packer.mjs:18-20`）とテストは `UNSUPPORTED_OPTION` で拒否している。
  また `:792` には「`Packer` は生成した契約表に無い」とあるが、`docxjs-option-contracts.mjs` には `packerRefusedArgs` がある。
- 修正案: note を「拒否」と「契約表の `packerRefusedArgs`」に直す。

### m2（Minor）: 上流では何もしない値まで拒否している（安全側の過剰拒否）
- 根拠: `Packer.toBuffer(doc, false)`、`PrettifyType.NONE`（`""`）、`overrides` に `[]` を渡すと、どれも `UNSUPPORTED_OPTION` になる。
  `[]` は上流のシグネチャの既定値（`packer.ts` の `overrides = []`）で、`false` は `convertPrettifyType` で `undefined` と同じ扱いになる。
  移行したコードがこれらを明示的に渡していると、ここで拒否される。
- 修正案: `false`、`""`、空配列を「指定なし」として受け付ける。拒否のまま残すなら、既知の差として ADR の note に書く。

### m3（Minor）: e2e が出力形式の一部を検査していない
- 根拠: 手で入れた変異のうち、次の 2 つが残った（e2e は 3/3 で通った）。
  - `toBlob` の MIME を `text/plain` にする。
  - `toStream` の chunk を `Buffer` ではなく `Uint8Array` にする。上流は Buffer を返す。
  同じ plan を 2 回 pack するテストも長さを比べるだけで、バイトの一致は比べていない。手元で同じ秒の中に 2 回呼ぶと一致した。
- 修正案: `blob.type`、`Buffer.isBuffer(chunk)`、`Date` を固定した 2 回の pack のバイト一致を assert する。

### nit
- `index.mjs` が `toPlan` を公開エントリから export している。上流にも d.ts にも無い名前で、内部の API が外から見える。
- `packer.mjs:10` で `new Error(\`${code} at ${path}: ${message}\`)` を作っているが、直後の `Object.assign` が `message` を
  上書きするので、組み立てた文言はどこにも出ない（`e.message` は Rust の message だけになる）。どちらかに揃える。

## 確認したこと（問題なし）
- tarball（`npm pack`）には `src/`、`wasm/`（js、`_bg.wasm`、d.ts）、`LICENSE-*`、`docxjs-option-contracts.mjs` が入る。
  `.gitignore` の `/wasm/` があっても `files` で取り込まれている。
- browser エントリ（`src/docxjs.js`）を Node で試した。`fetch` を `file:` 用に差し替え、`Buffer` を消して import した。
  Wasm が初期化され、`toBuffer` は `Uint8Array`、`toStream` は無し、base64 と Blob（MIME も正しい）は一致した。
- 拒否: JS の拒否は `DocxJSCompatError` になる。Rust の拒否（`UnknownStyle`、`InvalidXmlChar`、ペアになっていないサロゲート）は
  `name=DocxJSBuildError` の Error で、`code`、`path`、`message` を持つ。どれも出力は無い。拒否のあとも次の pack は成功する。
- CI: PR の run で `docx-node` が実際に起動し、27 tests pass / skip 0 だった（e2e と pack を含む）。`docx-package` フィルタには
  `*docx`、`crates/ooxml-docx-wasm/**`、`packages/docx/**` が含まれる。
- 手で入れた変異: `created` を渡さないと 2 件失敗、固定日付で 1 件失敗、bold を false にすると 1 件失敗した。
- ほかの open PR とのファイルの重なりは無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）
