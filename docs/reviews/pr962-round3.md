# PR #962 レビュー（Opus, round 3）

対象: impl/pptxgenjs-harness-diffs @ 46e4f39d

## 結論（先に）
round 2 の M1 は、挙動として直った。ただし、この修正に付けた e2e テストが、CI の `PPTX package tests (Node 26)` で `jszip` を解決できずに落ちている。
- ci-node.sh は、テストを tarball を入れた別のディレクトリで実行する。
- そこにリンクされるのは docxtemplater・pizzip・@xmldom だけ。
- ジョブが赤のままなのでマージできず、修正も CI では確かめられていない。
converged: no（Major 1）。

## 前ラウンドの解消状況
- M1（round 2）: 解消。pptxgenjs@4.0.1 の `defineSlideMaster`（body プレースホルダー）と ours を同じオプションで動かし、dump.py と `compare()` で段落を比べた。
  - 比べたケース:
    - 書式なし
    - fontSize
    - 配列（bullet なし、`bullet:true`、`indentLevel:1`）
    - `bullet:false`
  - `bullet`/`marL`/`indent`/`endPara` はすべて一致した。ours のスライドの段落は `<a:pPr marL="0" indent="0"><a:buNone/>`。
  - `load` したデッキの既存レイアウトのプレースホルダーは、引き続き継承する（model テスト「template placeholders keep their bullets」）。
  - 手書きの変異で、新しい e2e テストが落ちることを確かめた。`!target || layout.defined` を `!target` に戻すと、パッケージのディレクトリで 1 fail になる。
  - ほかに手元で回したもの: build.sh、pptxgenjs-model.test.mjs（162 pass）。

## Findings

### M1（Major）: 新しい e2e テストが CI で `ERR_MODULE_NOT_FOUND: jszip` になり、PPTX package tests が赤
- 根拠:
  - `pptxgenjs-e2e.test.mjs:712` の `await import('jszip')`。
  - CI の run 53108986284、ジョブ 164458574499: `Cannot find package 'jszip' imported from /tmp/tmp.…/pptxgenjs-e2e.test.mjs`。tarball 側は 41 pass / 1 fail。
  - `packages/pptx/test/ci-node.sh` がリンクするのは `docxtemplater pizzip @xmldom` だけ。`jszip` は package.json の devDependency にも無い（pptxgenjs の依存として、パッケージのディレクトリにだけ入る）。
  - パッケージのディレクトリで実行すると通るので、手元では見えない。
- 修正案: すでにリンクされている `pizzip` で zip を書き換える（`new PizZip(bytes)`、`.file(name, data)`、`.generate({ type: 'uint8array' })`）。
  - `jszip` を使い続けるなら、devDependency に入れ、ci-node.sh のリンクにも足す。

### 範囲外（記録だけ）
- 配列の text を `defineSlideMaster` のプレースホルダーに入れると、上流は run に `color 000000` を書き、ours は書かない（probe の slide 3）。
- bullet とは関係がなく、この PR の変更とも関係しない。マスターの tx1 も黒なので、描画は変わらないとみられる。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
