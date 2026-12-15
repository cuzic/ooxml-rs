# PR #579 レビュー（Opus, round 1）

対象: ci/xlsx-browser @ d84b8f6bf5a4b476aae91e4aa4310b45294bb4a5

## 結論（先に）
新ジョブは adapter を壊すと実際に落ち（変異 run で Chromium が `Could not find EOCD` で失敗）、revert 後は Chromium 145 / Firefox 146 の両方で PASS した（3m57s）。
スクリプトは `set -euo pipefail`、一時プロジェクトは trap で消え、HTTP サーバーは起動前に bind 済みで race が無く、失敗を隠す経路も見当たらない。
Blocker / Major は無い。path filter の漏れ、SheetJS tarball の完全性、README の手元手順の後退を Minor として挙げる。
converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- 変異 run（job 152601341454, head 0ebc0ad6、ce3bb608 の `sheetjs.js` 1 行変異を含む）:
  `run-distribution.mjs chromium` が `AssertionError ... 'FAIL Error: zip error: invalid Zip archive: Could not find EOCD'` で落ち、
  Python ラッパーの `check=True` で exit 1。失敗はジョブの失敗として届いている。
- 復旧 run（job 152605111437, head d84b8f6b = レビュー対象）: `chromium 145.0.7632.6 ... PASS`、`firefox 146.0.1 ... PASS`。
  revert 後の `packages/xlsx/src` は ce3bb608^ と差分無し。
- 非ルート配置: `run-distribution.mjs:34` の `/deployment/bundles.html?both` が残っている（`bundle.mjs:94-98` で配置）。
- Wasm 欠落: 404 を返す route の下で、新しい document から `import('../dist/both/bundle.mjs')` が reject することと、
  Wasm 要求が 1 回以上あったことの両方を確認している。旧版の「body が FAIL」よりも強い。
- required check: `xlsx-browser` は job レベルの `if` で skip されるので、skip は成功扱いになり詰まらない。
  push（main）は判定ステップを飛ばしてから無条件で走る。
- 第三者コード: `npm install --ignore-scripts`。ExcelJS / SheetJS のコードは Playwright の page 内（ブラウザの sandbox）と
  webpack の解析でだけ使われ、Node で実行されるのは playwright だけ。
- 他の open PR: #580（互換表の生成）が `packages/xlsx` に触るが、`test/ci-browser.sh`・`run-distribution.mjs`・
  workflow の新ジョブとは重ならない見込み。

## Findings

### m1（Minor）: path filter が Wasm の依存の一部を拾わない
- 根拠: `ooxml-xlsx` は `ooxml-schema` に依存し（`crates/ooxml-xlsx/Cargo.toml:19`）、Wasm の
  `zip`・`getrandom`（`wasm_js`）・`quick-xml` のバージョンはルートの `Cargo.toml` の `[workspace.dependencies]` で決まる。
  `Cargo.lock` はコミットされていない。それなのに filter（`ci.yml` の `xlsx-browser-changes`）には `crates/ooxml-schema/**` も `Cargo.toml` も無い。
  こうした PR ではブラウザジョブが skip され、main に push されて初めて走る。Major にしないのは、毎 PR 無条件で走る
  `XLSX package tests (Node 26)` が同じ `build.sh` で Wasm を作り、tarball を検証しているから。
  漏れが残るのは、ブラウザでだけ出る回帰（`getrandom` の backend など）に限られる。
- 修正案: filter に `'crates/ooxml-schema/**'` と `'Cargo.toml'` を足す（Issue の列挙に無かった分）。

### m2（Minor）: SheetJS の CDN tarball と推移依存が完全性で固定されていない
- 根拠: `ci-browser.sh` は `https://cdn.sheetjs.com/xlsx-0.20.3/xlsx-0.20.3.tgz` を `--no-package-lock` で入れていて、
  ハッシュを確かめていない。ExcelJS・webpack・playwright の推移依存も毎回解決し直す。
  CDN 側で中身が差し替わっても、そのまま参照実装として比較に使われる。
  `--ignore-scripts` が付いていて実行はブラウザの中だけなので、安全性の穴ではなく再現性の穴と判断した。
- 修正案: tarball を curl で取り、既知の sha512 と照合してから `npm install ./xlsx-0.20.3.tgz` する。
  余力があれば、lockfile を `packages/xlsx/test/` に置いて `npm ci` にする。

### m3（Minor）: README から、owner のマシンで動く手元手順が消えた
- 根拠: README の手順がスクリプトの実行だけになった。そのスクリプトは無条件に
  `npx playwright install --with-deps`（Linux では sudo で apt を回す）を実行するが、Ubuntu 26.04 では失敗する
  （PR 本文。作者自身も手元ではスクリプトをそのまま走らせず、手順をばらして回している）。
  さらに、`run-distribution.mjs:12` がまだ読む `OOXML_BROWSER_BINARY` の記述が README から消えた。
- 修正案: ブラウザのインストールを環境変数で飛ばせるようにし（例: `OOXML_SKIP_BROWSER_INSTALL=1`）、
  README に `OOXML_BROWSER_BINARY` と、26.04 での手元の回し方を 1〜2 文で戻す。

### n1（nit）: 手元で実行すると、ブラウザのキャッシュが残る
- 根拠: `~/.cache/ms-playwright` は trap の対象外（意図どおり）。README の「The project is removed on exit」は正しいが、
  数百 MB のキャッシュが残ることは書かれていない。
- 修正案: README に 1 文足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）
