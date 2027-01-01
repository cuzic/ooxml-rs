# PR #964 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m1-runs @ d0e59fcea3ffc9a8a23d32e7a8f62f10def2c9f7

## 結論（先に）
run と段落の新しいオプションは、試した組み合わせのすべてで上流（pptxgenjs 4.0.1）と XML の属性・子要素が一致した。
Rust の plan は範囲・型を検証し、拒否は byte-identical。ADR の note も挙動と合っている。
ただし、範囲外で受け付けた「数値の文字列の `line.width`」に、上流と黙って食い違う値（`"0"`）が 1 つある（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確かめたこと（問題なし）
同じ呼び出しを上流と ours の両方で実行し、`a:rPr` の属性（lang/dirty を除く）、`a:highlight`・`a:uFill`、`a:br` の位置、
`a:buAutoNum@startAt` を比べた（プローブはリポジトリの外。コミットしない）。18 ケース中 17 ケースで一致し、残り 1 つは n1。
- 継承: 形の `strike: 'dblStrike'`/`charSpacing`/`superscript`/`highlight` を、run の `false`/`0` が上書きしない。
- subscript と superscript: run に両方、形 sub と run sup、形 sup と run sub。どれも subscript が勝つ。
- highlight の条件: リンクの run（色は継承しない）でも、形の色、形の `fontFace`、run の `underline.color`、それぞれで書く。
  run だけの highlight も書く。scheme 色も書く。
- underline の継承: 形が `{style:'wavy', color}` のとき、run の `true` は `u="sng"` で uFill 無し、`{style:'dbl'}` も uFill 無し、
  `false` は形の下線を継承する。表のセルと run の `underline.color` も一致。
- softBreakBefore: 段落の先頭の断片、途中の空の断片、`\n` を含む断片、`breakLine` のあと、リンクの run、先頭の断片が空の段落。
  形に付けても上流は br を書かない（ADR の記述どおり。ours は `UNSUPPORTED_OPTION` で、安全側の拒否）。
- numberStartAt: `numberStartAt` が `startAt` より優先、`0` のときは `startAt` に落ちる、文字列の `'7'`、形に付けた場合。
- 文字列の `fill`（`'F2F2F2'`、`'#FF0000'`）と `line.width: '2'`/`'0x2'` は一致。`'red'`・`''`・`' '`・`'-1'`・文字列の `line` は
  `INVALID_VALUE`（上流は黙って 000000 などにするので、安全側の拒否）。ほかの入力の扱いは緩んでいない。
- Rust の plan: 先頭の run の `breakBefore`、break だけの段落、空のリンク付き run の前の break、空の run を飛ばしたあとの
  run 番号（`run_mut(written)`）、highlight と uFill の alpha は正しい XML になる。小数の `spc` は `InvalidPlan`。
  `tests/runs.rs` の拒否テストは byte-identical を確かめている。
- demo_text の u と strike を XML で直接比べた（下の m1 の dump の穴を避けるため）: 02・03 で一致。
- ADR-0037 の note「M1 additional unit A」と unit 7 の note の修正は、上の挙動と一致する。

## Findings

### M1（Major）: `line.width: "0"` が上流と黙って違う線幅になる
- 根拠: `outline()`（`packages/pptx/src/pptxgenjs/normalize.mjs`）は数値の文字列を `Number(raw)` に変えてから既存の経路に渡す。
  上流は `width: options.line.width || 1`（dist の `pptxgen.es.js:2205,2548`、src/gen-objects.ts）を **文字列のまま** 評価するので、
  `"0"` は真で残り、`valToPts("0")` で `<a:ln w="0">` を書く。ours は数値の `0` として扱い、`w="12700"`（既定の 1 pt）を書く。
  プローブ: `slide.addShape('rect', { x: .5, y: .5, w: 6, h: 1, line: { color: 'FF0000', width: '0' } })` → 上流 `w="0"`、ours `w="12700"`、どちらも Ok。
  この PR が新しく受け付けた値の形の中で起きる、Ok での黙った食い違い。
- 修正案: 数値に直した結果が 0 の文字列は `INVALID_VALUE` で拒否する（または上流どおり `w="0"` を書く）。テストと ADR の note の「numeric string」の行に足す。

### m1（Minor）: `dump.py` が `u` と `strike` を子要素として読み、比較していない
- 根拠: `packages/pptx/test/pptxgenjs/dump.py` の `run_props_of` は `one(rpr, "./a:u")` と `one(rpr, "./a:strike")` を読むが、
  どちらも `a:rPr` の **属性**。そのため dump の `u`・`strike` は常に null で、ハーネスはこの 2 つを比べていない
  （`u` は以前から。`strike` はこの PR で契約に入った）。PR 本文の「strike・u の差は 0」は、この dump では必ず 0 になる。
  手元で `rpr.get("u")`・`rpr.get("strike")` に直して scoreboard を作り直すと、差分は出なかった（挙動は今は正しい）。
  ADR-0037 の § Conformance の一覧（この PR で編集した行）は、underline と strike を比較するとしている。
- 修正案: 2 行を属性読みに直し、`harness.test.mjs` に u/strike を拾うテストを 1 つ足す。

### m2（Minor）: plan の JSON Schema が `breakBefore: false` を許し、Rust は拒否する
- 根拠: `plan.schema.json` の `breakBefore` は `["boolean","null"]`。`validate_paragraphs` は `false` を `InvalidPlan` にする
  （`tests/runs.rs` の `run_option_refusals`）。スキーマに通る plan を Rust が拒否する。
- 修正案: スキーマを `true` だけにする（`const: true` になる型を使う）か、ADR の note にスキーマより狭いことを書く。

### n1（nit）: |charSpacing| < 0.005 のとき、上流は `spc="0" kern="0"` を書き、ours は書かない
- 根拠: 上流の判定は入力値の真偽（`opts.charSpacing ? …`）で、丸める前に見る。`charSpacing: 0.004` → 上流 `spc="0" kern="0"`、ours は属性無し。
  見た目は同じ。ADR の「zero is omitted」は、丸めた後の 0 も省くと読める。
- 修正案: 直すなら判定を丸める前の値にする。直さないなら ADR に一言。

## 他の open PR との干渉
#962（impl/pptxgenjs-harness-diffs）が `normalize.mjs`、`deck.rs`、`plan.rs`、`plan.schema.json`、
`docs/compat/pptxgenjs-scoreboard.md`、ADR-0037 に触れている。後からマージする方は、スキーマと scoreboard を作り直すこと。

## 検証
- 上流と ours の比較: 上のプローブ（21 ケースの拒否・受け付けと、18 ケースの XML の比較）と、`scoreboard.mjs --keep` の demo_text デッキ。
- `node test/pptxgenjs/scoreboard.mjs --check`: 通過（dump を直した版でも scoreboard は変わらない）。
- Rust: 手元では回さず（heavy の待ち行列が長いため取り消した）、CI の結果を読んだ。`plan.schema.json` の鮮度テストを含む Rust の test/clippy/codegen ジョブは緑。
- CI: PPTX package tests、PptxGenJS harness/scoreboard、Rust の test/clippy/codegen は緑（libreoffice はレビュー時点で実行中）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
