# PR #974 レビュー（Opus, round 1）

対象: test/pptxgenjs-manual-check @ 03bbaf396e927da18c3a72f9c73a535e6c10ba18

## 結論（先に）
前提が揃えば 6 ファイルと CHECKLIST が生成され、既存の xlsx / pptx / docx の bundle も変わらない。
前提が欠けたときの飛ばし方と、生成に失敗したときの非 0 終了も正しい。
ただし、xtask は古い wasm を検出しない。しかもトップの CHECKLIST は「at commit `<HEAD>`」と書く。
このため owner が古いコミットの ours を現在のものとして実機確認しうる（M1）。
CHECKLIST にも、実際の出力と合わない記述が 3 点ある（m1–m3）。
converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（プローブ）
- 自分用のクローンで `npm --prefix packages/pptx ci` と `build.sh` を実行し（heavy.sh 経由）、`cargo xtask manual-check` を回した。
  rc 0、zip は 246 ファイル、`pptx/pptxgenjs/` には 6 つの pptx と CHECKLIST があった。既存の xlsx（68 ファイル）、
  pptx（64）、docx も従来どおり書かれた。
- 6 ファイルを python-pptx 1.0.2 で開き、スライド数（text 6、shape 2、image 5）と図形を出力した。
  demo_image 03 の 4 つの四角形の位置、スライド番号、番号付き箇条書き（5 始まり、Line 1–3）を確かめた。
- `NODE=/nonexistent`: rc 0。トップ表は `**skipped**: ... could not be run` になり、`pptxgenjs/` は作られない。
- wasm を退避した場合: rc 0。トップ表は `**skipped**: packages/pptx/wasm/... is missing; run ...` になる。
- `--version` だけ成功し、それ以外は exit 3 にする偽の node: rc 1。トップ表は `**failed**: ... exit status: 3` になる。
- 以上から、重点 2（飛ばしたことが見えるか）と重点 4（失敗時の非 0 終了）は満たしている。
  スクラッチは `$outdir` の中だけで、記録用の JSON は消している。第三者ファイルを新たに読む経路はない。

## Findings

### M1（Major）: 古い wasm で作った ours を検出せず、現在のコミットの出力として提示する
- 根拠: `pptxgenjs()`（`xtask/src/manual_check.rs`）は `packages/pptx/wasm/ooxml_pptx_wasm_bg.wasm` があるかだけを見る。
  wasm は `.gitignore` の対象（`packages/pptx/.gitignore` の `/wasm/`）で、版情報を持たない。xtask も版を照合しない。
  一方、`index()` はトップの CHECKLIST に「Generated ... at commit `<git rev-parse --short HEAD>`」と書く。
  そのため、以前のコミットで `build.sh` を回した checkout では、次の状態が起きる。
  - ours の Rust 側（plan の検証や XML の書き出し）は古いコミットのもの。
  - JS 側（`src/pptxgenjs/`）はその時点の作業ツリーのもの。
  - 表の状態は `written`、版は HEAD と表示される。
  基準 9 の実機確認はこの bundle だけを根拠にするので、修復ダイアログの有無や見た目の差を、誤ったコミットに帰属させる。
  JS と wasm の版がずれた組み合わせでは、どの版にも無い出力にもなりうる。
  owner の VM の時間は限られていて、確認をやり直しにくい。PR 本文の「build.sh を回す運用」は、CHECKLIST にも xtask の出力にも現れない。
- 修正案: `build.sh` が wasm の横に stamp を書く（`git rev-parse HEAD`、および `crates/` と `Cargo.lock` が dirty かどうか）。
  xtask は stamp と現在の HEAD（とソースの dirty 状態）を照合する。一致しなければ `Skipped`（理由と `build.sh` の案内つき）にし、
  一致したら stamp のコミットを `pptx/pptxgenjs/CHECKLIST.md` かトップ表に記録する。
  あわせて `node_modules/pptxgenjs/package.json` の version が 4.0.1 であることも確かめると、「upstream 4.0.1」の表示も保証できる。
  stamp の不一致で飛ばすテストを 1 つ付ける。

### m1（Minor）: C1/C2 は「欠けるのは custom geometry だけ」と書くが、ours の demo_shape はもっと多くの図形を欠く
- 根拠: `run-demo.mjs ours demo_shape` の記録では、slide 1 で `line.type`、`fill.type`、`points`、`lineSize`、`angleRange`、
  `lineHead`、`shapeName` が拒否される。python-pptx で数えると次のとおり。
  - slide 1: ours は図形 6 個、upstream は 13 個。ours には、回転していない長方形、楕円、角丸長方形、円弧、線 1 本、
    左の直角三角形、custom が無い。
  - slide 2: ours は 7 個、upstream は 13 個。ours には、OVAL (transparency:50)、OVAL (rotate:90, transparency:75)、
    ROUNDED-RECTANGLE、ARC、LINE size=4、CUSTOM が無い。
  ところが C1/C2 は、これらが「match upstream」すると書き、C2 は transparency 50/75 と角丸の dash の比較を求めている。
  owner は存在しない図形を探し、誤った失敗を報告することになる。
  C3 の「rectangle」も、ours の slide 1 では回転した長方形しか残っていない。
- 修正案: 冒頭の「ours refused ... CUSTOM_GEOMETRY」と C1/C2 を、実際に ours にある図形だけの記述に直す。
  拒否されたオプションを列挙し、C3 には回転長方形か右の直角三角形を指定する。

### m2（Minor）: D4 の小さい灰色の四角形 3 つは、同じ大きさの画像に完全に隠れていて、書かれた手順では確認できない
- 根拠: python-pptx で、demo_image 03 の位置と大きさを比べた。
  - contain: 四角形 0.60,4.65 3.00×2.00、画像 0.60,4.65 3.00×2.00
  - cover: 四角形 5.30,4.65 3.00×2.00、画像 5.30,4.65 3.00×2.00
  - crop: 四角形 10.00,4.65 3.00×1.50、画像 10.00,4.65 3.00×1.50

  ours も upstream も同じで、3 つとも画像が前面にある。そのため「look the same」は目で見て判断できない。
  「click ... the `crop` background」をすると、四角形ではなく画像が選ばれる。
  一部が見えていて、空の txBody の差を判断できるのは Rounding の四角形（7.00,1.00 6×3）だけ。
- 修正案: D4 は Rounding の四角形を主な対象にする。小さい 3 つについては、選択ウィンドウ（Alt+F10）か Tab で選び、
  入力した文字が画像の下に隠れることを書く。または、画像を一時的に非表示にする手順を書く。

### m3（Minor）: 基準 9 の手順（§ Conformance「PowerPoint」）のうち、この bundle が覆わない部分を書いていない
- 根拠: ADR-0037 は「demo outputs (blank and loaded)」を開き、「no repair prompt, PNG export, save and reopen
  (the ADR-0028 procedure)」を行うよう求めている。この bundle は blank deck だけを含み、CHECKLIST にも PNG の書き出しが無い。
  それなのに CHECKLIST の冒頭は「ADR-0037 acceptance criterion 9」と書く。既存 deck のテスト（基準 7）はまだ無く、
  loaded の出力は作れないが、そのことが明記されていない。そのため、この確認で基準 9 が閉じたと読まれうる。
- 修正案: A に PNG の書き出し（File > Export、または ADR-0028 の VM スクリプト）を足す。
  冒頭に「loaded deck の出力は existing-deck tests（基準 7）と一緒に別途」と書く。

### n1（nit）: demo_image 02 の本文に、bundle を作ったマシンの絶対パスが出る
- 根拠: upstream のデモが `path:"<checkout の絶対パス>/packages/pptx/test/pptxgenjs/upstream/images/..."` を本文に書き、
  ours と upstream の両方に入る。run-demo の stdout にも出る。デモ由来で避けられないが、
  owner に渡す zip にユーザー名入りのパスが入る。
- 修正案: CHECKLIST の「Known differences」の近くに「slide 2 のパス文字列は生成環境のもの」と一言書く（コードは変えなくてよい）。

## 他の open PR との干渉
`xtask/src/manual_check.rs`、`tools/lo-check/` に触る open PR は他に無い（`gh pr list` で確認）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
