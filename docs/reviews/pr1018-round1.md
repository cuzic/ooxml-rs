# PR #1018 レビュー（Opus, round 1）

対象: fix/pptxgenjs-table-level-refusals @ 5b672cfa12b915d20dce05925c9a0f14a0547000

## 結論（先に）
拒否は表レベルの `italic: true`・`underline: true`・`hyperlink` と、表のセル・run の `underline: true` だけに当たり、
addText・表の外の run・セルの italic/hyperlink・`false`・underline オブジェクトは変わらない。上流 v4.0.1 の dist を
同じ入力で動かし、拒否する値はすべて無視され、受け付ける値は ours と同じ出力になることを確かめた。
§5（記録前の拒否、autoPage と読み込んだ deck を含む）も成り立つ。converged: yes（Blocker/Major 0）。

## 前ラウンドの解消状況
初回。

## 確認したこと
- 上流（`node_modules/pptxgenjs/dist/pptxgen.es.js`、4.0.1）: セルへ継承するのは `:5305` の 11 キー（`italic`・`hyperlink` は無く、
  `underline` はある）。`underline: true` を `{ style: 'sng' }` にするのは `:2591-2592`（addTextDefinition）だけで、
  `:5925-5934` は object か string のときだけ `u` を書く。表レベルのオプションは `createHyperlinkRels`（`:2470, 2494`）にも渡らない。
  上流を実際に動かした結果: 表の `italic: true`・`underline: true`・`hyperlink`、セル・run の `underline: true` はどれも
  `<a:rPr lang="en-US" sz="1200" dirty="0">`（i・u 無し）。表の `underline: false`、セル・run の `underline: false` と表の
  `{ style: 'dbl' }` の組み合わせ（上流は `u="dbl"` を継承）も、ours の出力と一致した。
- ours のプローブ: addText の `underline: true`（オブジェクトと run）は受け付ける。autoPage でもセル・run の `underline: true` と
  表レベルの `hyperlink` は `UNSUPPORTED_OPTION`。`italic: 1`・`hyperlink: null`・`underline: true` と `italic: "yes"` の組は
  表レベルでは `INVALID_VALUE` が先。
- Err ⇒ byte-identical: e2e は読み込んだ deck で拒否の前後の `write` をバイト比較しており、実効がある。model も plan を比較している。
- golden 9 件: 形式は既存の `demo_master` の golden と同じ。どの reason にも owner 判断と上流の行がある。
  scoreboard の M2 compared 397→406 of 414 は、9 件が fail→pass に変わった差分と合う。
- 変異: PR 本文の 2 つ（表レベルの throw とセル・run の throw を殺す）は、それぞれ model と e2e の新しいテストで落ちる。意味のある変異。
- ADR-0037: 「拒否のままに決着」の段落は置き換えられ、「M2 完了」は無い。スコアは scoreboard と一致する。
- CI: PPTX package tests と PptxGenJS harness/scoreboard は pass。Rust・browser・libreoffice はレビュー時点で実行中。
- 干渉: normalize.mjs・ADR-0037・scoreboard に触るほかの open PR は無い。

## Findings
### m1（Minor）: セル・run では `underline: true` の拒否が、ほかのキーの不正値検査より先に出る
- 根拠: `normalize.mjs` の `tableCell` は `refuseUnderlineTrue` を `cellDefaults` と `style` の前に呼ぶ。そのため
  `{ underline: true, italic: 'yes' }` のセルは `UNSUPPORTED_OPTION rows[0][0].options.underline` になる。表レベルでは
  「不正な値は INVALID_VALUE が先」としており、順序がそろっていない。どちらも呼び出し時に拒否するので、挙動としては安全側。
- 修正案: セル・run でも検査の後（`cellDefaults`/`style` の後）に拒否を移すか、ADR に順序の違いを書く。

### n1（nit）: 古い note が「別の PR で」「ours は変わらない」のまま
- 根拠: ADR-0037 の「Left failing」（約 2320–2329 行）と提案表（2392 行）は、今回の決定の前の状態を書いている。
  日付つきの履歴として読めるが、新しい note への参照が無い。
- 修正案: 各所に「PR #1018 で適用済み」と一言足す。

### n2（nit）: テスト名が PR 本文と違う
- 根拠: e2e のテスト名は `M2 table italic, …`、PR 本文は `M2 table-level italic, …`。
- 修正案: どちらかに合わせる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
