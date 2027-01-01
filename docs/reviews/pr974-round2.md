# PR #974 レビュー（Opus, round 2）

対象: test/pptxgenjs-manual-check @ afbabee0e350a877b0068629c24fa0a18f95c695

## 結論（先に）
M1 の修正（`build.sh` が書く `wasm-build-stamp` と xtask での照合）で、問題だった状態は実際に拒まれる。
拒まれるのは、古いコミットでビルドした wasm と、`crates/` か `Cargo.*` を変更したままの状態の 2 つで、プローブで確かめた。
stamp は git にも npm pack にも入らない。
CHECKLIST の直し（m1–m3、n1）は、生成した pptx と合っている。
残りは Minor 2 件で、照合が作業ツリーの JS と wasm 本体の中身を見ていないことによる。
新しい Blocker / Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。自分用のクローンで `build.sh` を実行すると、stamp は `commit=afbabee0…` と `dirty=false` になった。プローブは次のとおり。
  - そのまま: `written`。`pptx/pptxgenjs/CHECKLIST.md` の冒頭に、stamp のコミットが書かれる。
  - `crates/ooxml-pptx/src/lib.rs` を変更: `**skipped**: crates/ or Cargo.* has uncommitted changes …`
  - 空のコミットで HEAD を進める: `**skipped**: the wasm was built at commit afbabee0…, not HEAD …`
  - 単体テスト `stamp_must_match_a_clean_head` は、stamp が無い、commit が無い、commit が違う、`dirty=true`、
    dirty 行が無い、いま dirty、の 6 通りを拒む。
  - `node_modules/pptxgenjs` の version が 4.0.1 でなければ飛ばす。
  - stamp は wasm を書き出した直後に書かれる。`set -e` のため、cargo か wasm-bindgen が失敗すると stamp は更新されない。
    したがって、同じ `build.sh` の中で「stamp だけが新しい」状態は起きない。
    wasm を変えないまま `build.sh` の後段（template や bundle）で失敗しても、wasm と stamp の組は一致したまま。
- m1（demo_shape）: 解消。C1/C2 の「ours にある図形と無い図形」、および拒否されたオプション（`line.type`、`fill.type`、`points`、`lineSize`、
  `angleRange`、`lineHead`、`shapeName`。slide 2 は `line.size`、`line.transparency`）が、round 1 の python-pptx の出力と
  `demo_shape.mjs` の呼び出しに 1 対 1 で合う。
  - slide 1: ours にあるのは、回転長方形、90° の楕円、y=4.4/5.2/5.6 の線、右の直角三角形。
  - slide 2: ours にあるのは、RECTANGLE、rotate:45、LINE 1–3、RIGHT-TRIANGLE、HYPERLINK-SHAPE。
  - 数（slide 1 は 13 個中 6 個、slide 2 は 13 個中 7 個）も合う。
  - C3 は、ours にある回転長方形と右の三角形を指している。
- m2（D4）: 解消。D4 は、一部が見えている Rounding の四角形（7.00,1.00 6×3）を対象にし、
  画像に完全に隠れた 3 つを確認の対象から外すと明記した。
- m3: 解消。冒頭で、この bundle が blank の出力だけを含み、基準 9 をこれだけでは閉じないことを述べている。
  A4 で PNG の書き出しを求め、その枚数（6、2、5）はスライド数と合う。
- n1: 解消。demo_image 02 のパスは生成したマシンのものだ、と Known differences に書いた。

## 確かめたこと（依頼の 1〜4）
- stamp の扱い: `git check-ignore` では `packages/pptx/.gitignore:6:/wasm-build-stamp` が効いている。
  `build.sh` のあとの `git status --porcelain` は空だった。`package.json` の `files` は
  `src`, `pptxgenjs-option-contracts.mjs`, `wasm`, `dist`, LICENSE で、stamp は `wasm/` の外にある。
  `npm pack --dry-run` の一覧にも stamp は無かった。
- CI は 16 件すべて pass。

## Findings

### m1（Minor）: ours の JS（`packages/pptx/src`）が dirty でも受け入れ、「clean sources」と書く
- 根拠: ours は、wasm と、作業ツリーの `packages/pptx/src/pptxgenjs/*.mjs` をその場で読み込んで生成される（`run-demo.mjs:65-66`）。
  一方、dirty の判定（`WASM_SOURCES`）は `crates`、`Cargo.lock`、`Cargo.toml` だけを見る。
  プローブとして `packages/pptx/src/pptxgenjs/index.mjs` に 1 行足すと、状態は `written` のままで、
  CHECKLIST は「wasm of commit `afbabee0…` … clean sources」と書いた。bundle を作る checkout に JS の未コミットの変更があると、
  ours が HEAD と違っても、HEAD のものとして提示される。
  M1 と同じ種類の問題だが、起きるのは生成する側の作業ツリーが汚れているときだけなので、Minor とする。
- 修正案: xtask の「いま dirty か」の判定に、`packages/pptx/src`、`packages/pptx/pptxgenjs-option-contracts.mjs`、
  `packages/pptx/test/pptxgenjs` を足す。stamp の `dirty` は wasm の入力だけを見ればよいので、今のままでよい。

### m2（Minor）: stamp が wasm の中身と結びついていない。wasm/ だけを差し替えると照合をすり抜ける
- 根拠: stamp は commit と dirty しか持たず、`packages/pptx/wasm/` の外にある。
  HEAD で一度 `build.sh` を回した checkout では、stamp は HEAD と一致する。その後で、別の worktree の `wasm/` をコピーした場合や、
  `build.sh` 以外（`spikes/0037-pptxgenjs/s1b/*.sh` など）が `wasm/` を書き換えた場合も、照合は通る。
  プローブとして template 用の wasm に差し替えたところ、今回は node の段階で `**failed**` になって止まった。
  しかし、同じ API を持つ別コミットの wasm なら `written` になる。起きる条件が狭いので Minor とする。
- 修正案: `build.sh` で `sha256=<ooxml_pptx_wasm_bg.wasm と ooxml_pptx_wasm.js のハッシュ>` も stamp に書き、xtask で照合する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
