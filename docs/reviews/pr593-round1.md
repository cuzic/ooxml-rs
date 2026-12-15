# PR #593 レビュー（Opus, round 1）

対象: ci/xlsx-browser-pin-deps @ fa0e934b

## 結論（先に）
検証しているパッケージの直接依存 5 件を browser-project に同じ版で足し、lockfile で固定した。2 つの manifest の `dependencies` が完全一致しなければ、取得の前に止まる。
2 回目のインストールは `--offline` で、検証対象の tarball 1 件だけを入れる。lockfile にない依存が要ると、黙って解決せずに失敗する。
converged: yes。

## 前ラウンドの解消状況
- #588 m1: 解消。CI のログでは、2 回目のインストールで追加されたのは検証対象の 1 件だけで（`added 1 package`）、Chromium と Firefox の両方が PASS した。
- #588 n1: 解消。SheetJS は `npm ci` の時点で lockfile から入るので、再指定を削除した。

## Findings
なし。

## 確認したこと（問題なし）
- lockfile の `resolved` は 262 件すべてが registry.npmjs.org で、残る 1 件は照合済みの `file:xlsx-0.20.3.tgz`。
- 既存のテスト用パッケージを devDependencies に移したことで、lockfile には `dev: true` が付く。`npm ci` は既定で dev も入れるので、挙動は変わらない。
- 版のずれのチェックは `set -euo pipefail` の下で `assert.deepStrictEqual` を使う。版を 1 つ変える変異で失敗することは、PR 本文に記録がある。
- 同じファイルに触る open PR はない（#590 は `packages/xlsx/package.json` の devDependencies を変えるが、比較するのは `dependencies` だけ）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
