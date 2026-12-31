# PR #813 レビュー（Opus, round 1）

対象: loop-m1u16 @ 6eabcd686406696799877ccbf0bc6f8097f0f61f

## 結論（先に）
単一ファイル版 `./pptxgenjs/bundle` は共有 Wasm を base64 で埋め込み、`fetch` を消した Node でも、Wasm を 404 にしたブラウザでも動く。
installed-tarball の検査は、手書きの変異 6 つをすべて検出した。tarball に余計なファイルや秘密は入っていない。
converged: yes（Blocker/Major 0）。ただし、提案されている CI ジョブは今の `ci-browser.sh` のままだと、まっさらな runner で落ちる（m1）。
ジョブを足す前に直すこと。

## 確かめたこと（PR の head、main は取り込んでいない）
- `ooxml-pptx-wasm` を build.sh と同じ設定で release ビルドし、`build-bundle.mjs` と `test/build-pptxgenjs-bundle.mjs` を実行した。
  esbuild は手元のキャッシュにあった 0.28.2 を使った（PR の指定は 0.28.1）。
  `dist/pptxgenjs.bundle.js` は 4,737,758 B で、予算 5,400,000 B に収まる（ADR note の値は 4,736,846 B）。
- リポジトリから `node --test test/dist.test.mjs test/pptxgenjs-model.test.mjs` を回し、37 件すべて通った。
- `npm pack --offline` の中身は `dist/{pptxgenjs,template}.bundle.{js,d.ts}`、`src/**`、`wasm/*`、LICENSE 2 つ、README、
  `package.json`、`pptxgenjs-option-contracts.mjs` だけ。`test/`、`browser-project/`、`.env` などは入らない。
  展開した tarball を別の空のプロジェクトに `--offline` で入れ、`dist.test.mjs` を回すと 2/2 通った。
- `pptxgenjs.bundle.d.ts` は `src/pptxgenjs.d.ts` をコピーしたもので、相対 import を含まないので、コピーしても壊れない。
- ブラウザ: `browser/build.mjs` と `run-distribution.mjs` を、tarball を入れたスクラッチのプロジェクトから回した。
  esbuild 0.28.2、Playwright 1.66.1 のクライアント、キャッシュにあった Chromium 161 と Firefox 162 を使った。
  両方のエンジンで native / esbuild / single-file が 22,093〜22,094 B を書き、single-file の `.wasm` 取得は 0 回で、Wasm が 404 のときは import が reject された。
- 手書きの変異（コミットはしない）:
  | 変異 | 結果 |
  | --- | --- |
  | A: 単一ファイル版で `init()` を引数なしで呼ぶ（埋め込みを使わない） | `dist.test.mjs` の 2 件が失敗 |
  | B: 単一ファイル版で `src/api.js` と `src/prompt.js` を side-effect import する | esbuild が tree-shake して出力が同じバイトになった。等価な変異なので、検査の穴ではない |
  | B2: B と同じ 2 つを `globalThis` に保持して実際に取り込む（+4 KB） | template JS のマーカー検査が失敗 |
  | C: `src/pptxgenjs.js` が `./api.js` を取り込む | model test の metafile 検査が失敗 |
  | D: `pptxgenjs-node.js` で Wasm が無いときのエラーを別の例外に差し替える | missing-Wasm の test が失敗（`/ENOENT/` に一致しない） |
  | E: `package.json` の `files` から `dist` を外して pack する | tarball に対する `dist.test.mjs` の 2 件が失敗 |

## Findings

### m1（Minor）: `ci-browser.sh` は、まっさらな CI ジョブでは build.sh の前提を満たさずに落ちる
- 根拠: `packages/pptx/build.sh:5-8` は `packages/pptx/node_modules/esbuild` が無いと exit 1 する。
  `test/ci-browser.sh` は、スクラッチ側の `npm ci` は行うが、`npm --prefix "$package_dir" ci` を呼ばない（`ci-node.sh` は呼んでいる）。
  さらに、`npx playwright install chromium firefox` に `--with-deps` が無い。xlsx の `ci-browser.sh` は既定で `--with-deps` を付けており、無いと ubuntu-24.04 で Firefox の共有ライブラリが足りない可能性がある。
  Codex のレビューが出した P2 と同じ問題。
- 修正案: build.sh の前に `npm --prefix "$package_dir" ci` を入れる。Playwright の導入は xlsx の形
  （`OOXML_SKIP_PLAYWRIGHT_DEPS` が無ければ `--with-deps`）に揃える。キャッシュへのフォールバックは
  `CHROMIUM_PATH`/`FIREFOX_PATH` が明示されたときだけにする。`sort -V` で最新を拾うと、pin した版と違うブラウザで通ってしまうため。

### m2（Minor）: PR 本文に変異の一覧と CI の提案が無いが、ADR note は「PR 本文にある」と書いている
- 根拠: PR 本文は loop の Verify と Review の表だけ。ADR note の末尾は「Mutations for each new check are listed in the PR body. CI wiring … is proposed in the PR body」と書いている。AGENTS.md の「変異を用意しテストで落ちることを確かめる」の記録が無い。
- 修正案: PR 本文に上の変異表（A〜E）と下の CI 案を書く。書かないなら ADR note のその 2 文を直す。

### m3（Minor）: CI で回る bundler 検査は、installed tarball ではなくリポジトリのソースを bundle している
- 根拠: `ci-node.sh` は `pptxgenjs-model.test.mjs` を `$test_dir` から実行する。そのため `bundle-fixture.mjs` の
  `@ooxml-rs/pptx/pptxgenjs` は、self-reference でリポジトリの `packages/pptx` に解決される。tarball を bundle する検査は
  `browser/build.mjs` だけで、CI にはまだ入っていない。tarball の `files` の欠落（変異 E）は `dist.test.mjs` が拾うので、
  `./pptxgenjs` の bundler 経路だけが穴になる。
- 修正案: browser ジョブを CI に入れれば塞がる。それまで ADR note の「installed-tarball checks」の文に、
  Node 側の bundler 検査はリポジトリのソースに対するものだと書く。

### n1（nit）: 本番のビルド手順が `test/` にあり、blank-deck の初期化が二重になっている
- `build.sh` が `test/build-pptxgenjs-bundle.mjs` を呼ぶ。`build-bundle.mjs` と同じく、パッケージの直下に置くのが自然。
- stdin の `blankDeckInfo` の初期化（`version: 1`、`created` …）は `src/pptxgenjs.js` の写し。
  plan の version を上げたときに片方だけ直す危険がある。どちらかから共通のヘルパーを import するか、少なくとも相互参照のコメントを書く。

## CI 組み込みの提案（妥当性の判断）
`xlsx-browser` と同じ形の `pptx-browser` ジョブ（ubuntu-24.04、`timeout-minutes: 20`、Node 24、Rust 1.99 と wasm32、
wasm-bindgen 0.2.130 のキャッシュ、`if: push || pptx-package`、`run: bash packages/pptx/test/ci-browser.sh`）でよい。
入れる前に m1 を直すこと。`dist.test.mjs` は `ci-node.sh` のループ（`pptxgenjs-*` 以外をコピーする）で、既存の `pptx-node` ジョブがすでに拾うので、追加の配線は要らない。

## main との衝突の解き方で気をつけること
- `docs/adr/0037…`: main には M1 unit 1/3/7/4 の note がある。unit 16 の節は消さずに末尾へ足す。
  Q3 note 3 の 1 行の変更（`./pptxgenjs/bundle` の記録）も残す。
- `pptxgenjs-model.test.mjs`: 両方が先頭の import と末尾のテストを足している。main 側のテストと assert をすべて残し
  （弱めない）、import は和にして、重複した名前を出さない。
- main は `crates/ooxml-pptx-wasm`（plan.rs、deck.rs）を伸ばしている。取り込んだ後に単一ファイル版のサイズを測り直し、
  ADR note の数値（4,736,846 B など）を更新する。予算 5,400,000 B に収まるかもその時に確かめる。
- `src/pptxgenjs.js` は main で変わっていないが、取り込み後も stdin の bootstrap（n1）と同じ内容かを見る。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）
