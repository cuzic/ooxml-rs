# packages/docx: `@ooxml-rs/docx/docxjs` 入口、Packer、Wasm の組み込み、e2e（ADR-0038 M1 unit 3）

共通の規則は docs/tasks/du-common.md。pptx の対応物は PR #708（`packages/pptx/src/pptxgenjs*.js`、`build.sh`、
`test/pptxgenjs-e2e.test.mjs`、`test/pptxgenjs-readback.py`）。

## 目的
du1（Wasm）と du2（JS モデル）をつなぎ、`import { Document, Packer, … } from '@ooxml-rs/docx/docxjs'` で
docx を書けるようにする。

## スコープ
- `packages/docx/build.sh`: `ooxml-docx-wasm` を wasm32 でビルドし、`wasm-bindgen` で `packages/docx/wasm/` に出す
  （pptx の build.sh に倣う）。ループの verify が毎回走らせるので、`npm ci` 無しで動くこと（cargo と wasm-bindgen だけ）。
- `src/docxjs.js`（ブラウザ）、`src/docxjs-node.js`（Node）、`src/docxjs.d.ts`、package.json の `exports["./docxjs"]`。
  Wasm は import 時に初期化（§7、top-level await）。
- `Packer.toBuffer` / `toBlob` / `toBase64String` / `toString`（upstream の出力形式に合わせる）/ `toStream`（Node のみ）。
  `created` は呼び出し時の `Date` を秒精度 UTC で plan に入れる。Rust のエラーは `{ code, path, message }` を持つ
  JS の Error にする。
- e2e `test/docxjs-e2e.test.mjs` と `test/docxjs-readback.py`（`python3 -I`、python-docx。エンティティ解決なし）:
  段落・見出し・run の書式・ページ設定・core properties を読み戻す。Wasm のビルドが無いときは e2e を skip せず失敗させる
  （verify が build.sh を先に走らせる）。
- CI: `.github/workflows/ci.yml` に packages/docx のジョブ（pptx の Node ジョブに倣う。`changes` のフィルタに
  `packages/docx/**` と `crates/ooxml-docx-wasm/**`、`crates/ooxml-docx/**`）。ci 用スクリプトは `packages/docx/test/ci-node.sh`。
- ADR §"Conformance" の受け入れ基準 8（インストールした tarball での import 確認）: `npm pack` した tarball を
  一時ディレクトリに展開して import する test（ネットワーク不要）。

## 受け入れ条件
- ADR 冒頭の 2 つの例のうち `new Document` の例が動き、python-docx で読み戻せる。
- 初期化時間と `Packer.toBuffer` 時間（小さい文書と 200 段落）を ADR note に書く（S1 の 5 番の残り）。
- ADR-0038 の note「M1 unit du3」。
