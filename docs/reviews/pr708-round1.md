# PR #708 レビュー（Opus, round 1）

対象: impl/pptxgenjs-entry @ c1754950cf1217d3050ea4d61bfc74547d727eac

## 結論（先に）
converged: yes。Blocker/Major なし。Wasm 初期化は `./template` と同じ glue モジュール
（`../wasm/ooxml_pptx_wasm.js`）を共有し、wasm-bindgen の `__wbg_init` が in-flight promise を
共有するため二重初期化しない。feature gating は `--no-default-features` の wasm32 clippy
（-D warnings）と native clippy が通る。

## 確認した点
- 初期化共有: node 版は先に `init({module_or_path})` してから共通 entry を動的 import
  するので、2 回目の `init()` は `wasm !== undefined` で戻る。失敗時は import が reject
  （browser-entry テストで確認、失敗後の再試行も 1 回の fetch で済む）。
- `./bundle`: stdin が pptxgenjs を import しない。esbuild plugin が glue と bytes の両方を
  template-only 出力へ向ける。`resolve(argv[2])` は build.sh が repo root で呼ぶので
  相対 `CARGO_TARGET_DIR` でも動く。ADR note の実測（2.63 MB < 3 MB）と整合。
- writeFile: 拡張子の補完と戻り値（fileName）は upstream pptxgen.ts:596-631 と同じ。
- ci-node.sh: 旧テスト（model、contract、browser-entry、imports.mts の tsc 2 通り）は残り、
  e2e と python 読み戻しが追加。venv の python3 を PATH 先頭に置き `python3 -I`。
- 絶対パス・マシン固有情報なし。`files` に option-contracts が入り、types は解決する。

## Findings
### m1（Minor）: browser の writeFile が Blob を `application/zip` のまま download
- upstream は `application/vnd.openxmlformats-officedocument.presentationml.presentation` に包み直す
  （pptxgen.ts:458）。Blob は document.body に anchor を append するが `display:none` なし。
- 修正案: MIME を包み直し、anchor を非表示にする。
### m2（Minor）: `writeFile('name')`（文字列）の非推奨警告なし
- upstream は console.warn する。挙動は同じ。
### m3（Minor）: `compression` を `UNSUPPORTED_OPTION` で拒否
- upstream は受け付ける。ADR の意図通りなら文書化のみ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）。ローカルで通したのは clippy のみ。
e2e と ci-node.sh 全体は CI の結果を読むこと。
