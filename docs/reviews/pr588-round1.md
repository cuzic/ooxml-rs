# PR #588 レビュー（Opus, round 1）

対象: ci/xlsx-browser-pin @ 8f83cf97f4e0d608621fd4b4a34bc90ff51eb557

## 結論（先に）
SheetJS tarball の照合は `set -euo pipefail` の下の `sha512sum --check` で、検証したファイルと同じパスを `npm ci` が使い、
さらに lockfile の `integrity` も同じ値なので、照合は二重にかかっていて迂回できない。lockfile の `resolved` は
registry.npmjs.org と `file:xlsx-0.20.3.tgz` だけで、CI の browser ジョブは Chromium / Firefox とも PASS。
残るのは、後から入れる検証対象パッケージの推移的依存が固定されない点（Minor）だけ。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し。#579 m2 への対応としては、SheetJS の取得元とツール群の固定は達成されている）

## 確認したこと
- コミットされた hex SHA-512 を base64 にすると、lockfile の `node_modules/xlsx` の `integrity`
  （`sha512-oLDq3jw7…AJA==`）と一致する。`npm ci` も同じ値で tarball を検証する。
- 2026-12-15 に CDN から取得し直した tarball の `sha512sum` もコミット済みの値と一致した。
- 空の値・形式不正の行では `sha512sum --check` が「no properly formatted checksum lines」で非 0 を返し、`set -e` で止まる。
  PR 本文の変異（1 文字変更で `FAILED` → 終了コード 1）とも合う。
- lockfile の `resolved` 258 件のうち 257 件は `https://registry.npmjs.org/`、1 件は `file:xlsx-0.20.3.tgz`。`integrity` も 258 件ある。
  CDN の URL は lockfile に残っていない。
- 2 回目の `npm install` には `--no-save` が付いていて、lockfile と package.json は書き換えない。CI ログでは
  `npm ci` が 257 件を追加し（`added 257 packages`）、2 回目は 6 件だけを追加している。
- `npx playwright` は lockfile の playwright 1.58.2 の bin を使うので、ブラウザの版は lockfile と揃う
  （ログ: chromium 145.0.7632.6、firefox 146.0.1 とも PASS）。
- パスフィルタ `packages/xlsx/**` に `test/browser-project/` も含まれ、`ci.yml` の変更は不要。
- CI run 49586554639 は 11 ジョブすべて success（browser ジョブ 152692081961 を含む）。LibreOffice manual-check も success。
- 他の open PR では #586 が `packages/xlsx/README.md` に触るが、別の節（互換表）なので衝突の心配は小さい。

## Findings

### m1（Minor）: 検証対象パッケージの推移的依存が lockfile の外で解決される
- 根拠: `npm install --ignore-scripts --no-save ./xlsx-0.20.3.tgz "./$tarball"` で入る `@ooxml-rs/xlsx` の依存のうち、
  `@xmldom/xmldom`、`cfb`、`parse5` は lockfile に無い。これらの依存（`cfb` → `adler-32 ~1.3.0`、`parse5` → `entities ^6`
  など）は範囲指定なので、実行のたびに registry の最新が入りうる（CI ログ 686 行目の `added 6 packages`）。
  Issue の目的（「毎回違うものが入って結果が揺れないようにする」）に対して穴が残る。
  ただし、Issue の範囲（検証対象の tarball は lockfile に入れない）には沿っている。利用者が実際に受け取る依存木はこちらなので、
  固定しないこと自体にも意味はある。
- 修正案: 固定したいなら `browser-project/package.json` に、アダプタの直接依存を同じ版で加えて lockfile を作り直す
  （npm は満たされた依存を再解決しない）。固定しないなら、その判断を README かスクリプトのコメントに 1 行書く。follow-up でよい。

### n1（nit）: 2 回目の `npm install` に `./xlsx-0.20.3.tgz` を渡し直している理由が書かれていない
- 根拠: `ci-browser.sh` の 2 回目の `npm install` で、`./xlsx-0.20.3.tgz` は lockfile 経由ですでに入っている。
  渡し直しても害はない（照合済みの同じファイルを使う）が、意図が読み取れない。
- 修正案: 不要なら外す。必要なら、理由をコメントで 1 行書く（`--no-save` で SheetJS が prune されるのを避けるため、など）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
