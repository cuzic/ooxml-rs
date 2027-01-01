# PR #1020 レビュー（Opus, round 1）

対象: fix/pptxgenjs-autopage-empty-rows @ 7f50a8036a6573d4fbad54fb4ad2b54d4d4595e1

## 結論（先に）
`added[i] === 0` で空段落にする条件は、試したすべての入力で upstream（node_modules の 4.0.1 dist）の
`tgtCell.text.length === 0` と一致した。main で一致していた入力が崩れた例はない。テストは条件の半分
（ループが届かないセル）だけを固定していて、「届いたが語のない行だけ」の半分は固定していない（m1）。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
初回。

## 検証
- 差分プローブ（リポジトリ外のスクラッチ）: 同じ入力を upstream の `addTable`（各スライドの
  `arrTabRows`、`text: []` を BARE、`[{text:''}]` を PAD と分類）と ours の plan（段落が
  `{ runs: [], endPara: { lang: 'en-US' } }` そのものなら BARE）に通し、ページごとのセルの分類と文字列を比べた。
  35 入力。
  - ループが届かないセル（`[['A\nB\nC\nD','x']]`、3 列の末尾、`emptyArr` を中央と末尾に置いた形、
    repeat header、link、fontSize/fontFace 付き、2 行目が続く形）: 一致。
  - 届くが行がないセル（`[['x','A\nB\nC\nD']]`、colspan 2 を後ろに置く形、複数ページ、`autoPageSlideStartY`）: PAD で一致。
  - 語のない行だけで届くセル（大きすぎる最初の語、`h: 1.25, colW: [1, 0.3]`、`[['A\nB\nC','x\nWwww…']]` とその列を入れ替えた形）:
    2 ページ目は upstream も ours も BARE で一致。改行だけの run（`'x\n\n\n'`）は語のある行なので、upstream も ours も PAD。
  - colspan（先頭と末尾）: 一致。rowspan は ours が `options.rowspan` を拒否する（main も同じ。この PR の範囲外）。
  - 1 ページ目と 2 ページ目以降: 改ページは周回の頭（`i = 0`）でしか起きないので、BARE になるのは行の最後の周回に限られる。
    1 ページ目で行が終わる場合（`firstPageBreak`、`emptyArrLast`）も一致。
  - main の `auto-page.mjs` に差し替えて同じ 35 入力を流すと、14 入力が upstream と食い違った（この PR で直った 12 と rowspan の拒否 2）。
    PR head で残る食い違いは rowspan の 2 入力だけ。
- XML: upstream は `text: []` のセルを `genXmlTextBody` の最後の確認で `<a:p><a:endParaRPr/></a:p>` と書く
  （dist 6291-6292）。ours は `lang="en-US"` 付きになる。`lang` は owner-inbox 6 の XML だけの違いで、
  描画に影響しないので扱いは既存の空 run 配列と同じ（n1）。
- スコアボード: 変わったのは 65.1/65.2 の行、その詳細節の削除、M2 の合計（397→399）、`case_m2_slide.addTable` の行（188→190）だけ。
- ADR-0037 の note: 条件・出典・結果は上の挙動と一致する。「M2 完了」の記述はない。414−399=15 件は note の内訳の合計と合う。
- CI（7f50a803）: PPTX package tests、PptxGenJS harness and scoreboard、browser distribution はすべて pass。
  Rust と libreoffice のジョブは pending（Rust には触れていない）。

## Findings

### m1（Minor）: 語のない行だけで届くセルを空段落にする条件が、テストで固定されていない
- 根拠: `fragment` の条件を「このページでループが届いたか」（`hit[i]`。届くたびに 1 にし、改ページで 0 に戻す）
  に変える変異を入れても、`node --test --test-name-pattern=autoPage test/pptxgenjs-model.test.mjs` は
  22 件すべて pass する。この変異では、上の `[['A\nB\nC','x\nWwww…']]`（`h: 1.25, colW: [1, 0.3]`）の
  2 ページ目の 2 列目が upstream と食い違う（upstream は BARE、変異は PAD）。
- 修正案: この入力で 2 ページ目の 2 列目が `{ runs: [], endPara: { lang: 'en-US' } }` になるテストを 1 つ足す。

### n1（nit）: note の「no paragraph properties, no run, no end size」は `lang` に触れていない
- 根拠: ours は `endParaRPr lang="en-US"` を書く（owner-inbox 6 の既知の違い。ADR-0037 の「Vendored demos and owner decisions」）。
- 修正案: 「`lang` だけは既存の空 run 配列と同じく付く」と一言足す（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
