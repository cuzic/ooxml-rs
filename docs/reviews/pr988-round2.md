# PR #988 レビュー（Opus, round 2）

対象: impl/pptxgenjs-m2-harness @ 6bceb287150c28950dc34c1604da16cd26f21a8e（修正 30f62106、main の取り込み 6bceb287）

## 結論（先に）

M1 と M2 は、pptxgenjs@4.0.1 を動かして比べると直っている。m1 と m2 も解消した。新しい Blocker と Major は無い。
M1 の拒否は、上流で意味のある出力になる呼び出しを巻き込まない。巻き込むのは、上流で出力が変わらない呼び出し
（スロットと同じ値の指定など）だけで、安全側の過剰拒否（nit）。converged: yes。

## 前ラウンドの解消状況

- M1: 解消。プローブ（書式付きと書式なしの body スロットに `addText`）では、オブジェクト単位の `bullet`、`lineSpacing`、
  `lineSpacingMultiple`、`objectName`、スロットが設定している `fontSize` は、どれも `UNSUPPORTED_OPTION` になった。上流はこれらの値を
  黙って捨てる（`buNone`、lnSpc なし、`sz` はスロットの 2800）。run 単位の `bullet` と `lineSpacing` は、ours も上流も
  `buChar` と `spcPts 4000` を書く。スロットが設定していないキー（`color` だけのスロットに `fontSize: 10`）は、ours も上流も
  `sz="1000"` で、色はスロットの `404040` になる。run 単位の `color` も、両方 `FF0000` になる。
- M2: 解消。autoPage の表で比べた。`'  x\ny  '` は `x` / `y`、`[{text:'Acc'},{text:' Col '}]` と `[{text:'Acc '},{text:' Col'}]` は
  `Acc`、`Col`、改行を含む run `' p\nq '` は ` p` / `q `、`7` は `7`。どれも上流の dump と一致した（ours の run 分割は
  `merge-equal-runs` で吸収される）。
- m1: 解消。reason と ADR の表に、編集画面だけの差（コンテンツ挿入のアイコンと、受け付ける内容）を書いた。
- m2: 解消。`deck.rs:879` の `validate_paragraphs` を消すと、`defined_layout_formatted_prompt` が落ちる（52 pass、1 fail。
  `touch` のあと `tools/heavy.sh` で実行）。
- m3（既存、follow-up）: この PR の範囲外。LAYOUT_WIDE での上流の既定幅の件は、Issue を立てて扱う。

## 確認したこと

- **拒否の巻き込み（確認 2）**: 上流の A.3 は `Object.assign({}, itemOpts, placeHold.options)` で、オブジェクトの options だけを
  上書きする。run の `cleanOpts` は、色の既定値として合成後の `newObject.options.color` を読むだけ（`dist/pptxgen.cjs.js:2525-2527`）。
  スロットのキーと同じ名前の呼び出し側の値は、オブジェクト単位でも run 単位でも効かない。ほかの効果も無い。よって、
  「スロットが設定している書式のキー」を拒否しても、上流で意味のある出力を失わない。
- **PlaceholderKind（確認 3）**: `crates/ooxml-pptx/src/write/layout.rs:39-55` の `pub enum PlaceholderKind` に
  `#[non_exhaustive]` は無い。バリアントを足すと、外部の網羅的な `match` が壊れるので、semver 上は破壊的変更になる（0.1.0 なので
  minor の版上げで済む）。一方、読み取り側はすでに `obj` を body の仲間として扱っている（`resolve.rs:323, 1703`、
  `slides.rs:1716, 1745`）。足すのは小さな変更で済む見込み。ただし、描画は変わらないので、owner の基準（描画と意味が
  変わらない差は known）の範囲で known のままにするのは妥当（n2）。
- **remerge-diff（確認 4）**: `git show --remerge-diff 6bceb287` の差は `docs/adr/0037-…md` の末尾だけ。`fill.type`（#979）の節を前に、
  「M2 setup unit」の節を後に置き、Result を 343/354、489/489 に直している。コミットメッセージの説明と一致し、
  ほかのファイルは main 側のまま。
- **検証**: node は model と generated が 191 pass、`harness.test.mjs` が 14 pass、`scoreboard.mjs --check` も通った（M1 10/10、
  全体 29/81、343/354、489/489）。CI は `test, clippy, codegen --check (Rust 1.99)`、PPTX package tests、PptxGenJS harness が
  6bceb287 で pass。`libreoffice` はレビュー時点で pending。

## Findings

### n1（nit）: 上流で出力が変わらない呼び出しも拒否する

- 根拠: `fontSize: 28` のスロットに `fontSize: 28` を渡す呼び出しや、`bullet: false` を渡す呼び出しは、上流では出力が同じ
  （プローブ `fszSame`）。ours は `UNSUPPORTED_OPTION` にする。安全側の拒否で、デモの点数は変わらない。
- 修正案: 直さなくてよい。残すなら ADR の note に「同じ値でも拒否する」と一文書く。

### n2（nit）: `placeholder-obj-type` の「公開 API の変更が要る」は、変更の小ささを書いていない

- 根拠: 上の確認 3。バリアントを 1 つ足すのは semver 上は破壊的変更だが、0.x では minor の版上げで済む。読み取り側は
  すでに `obj` を扱える。
- 修正案: follow-up の候補として note に一文残す（`PlaceholderKind::Object` を足す。足すなら同時に `#[non_exhaustive]` を付けるかどうかも決める）。

### n3（nit）: 上流は defined スロットの `bodyPr` をスライド間で共有する（上流の欠陥、記録だけ）

- 根拠: A.3 の浅いコピーで、スロットの `_bodyProp` オブジェクトを同じスロットに入れたすべてのテキストが共有する。
  プローブ `leak`（スライド 1 に `margin: 10, valign: 'bottom'`、スライド 2 は指定なし）では、上流は両方のスライドに
  `lIns=127000 …` を書き、`anchor` は両方とも無い。ours はスライド 1 にだけ `anchor="b"` と inset を書く。これは criterion 3 の
  「上流の欠陥は再現しない」に当たり、ours の挙動で正しい。ただし、まだどこにも記録されていない。
- 修正案: 上流の欠陥として ADR の note に一文書く（デモでは起きない）。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 3）
