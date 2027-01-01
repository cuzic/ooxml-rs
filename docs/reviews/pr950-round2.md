# PR #950 レビュー（Opus, round 2）

対象: test/pptxgenjs-harness @ 32143efb

## 結論（先に）
round 1 の 5 件（M1 m1 m2 m3 n1）は挙動として直っている。修正が新しく持ち込んだ Blocker/Major は無い。
`pres.theme` の contract 追加は既存の実装（`index.mjs` の `themeKeys`）の記述で、実行時の挙動は変わらない。
`createPptxGenJS` の公開面も変わらない。新しい差 9・10 は、CI が実際の出力から生成した本物の差。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。round 1 と同じ手書き変異を新しい `dump.py` で再実行した。upstream の `demo_image` slide4 に次の 4 つを入れ、
  すべて差として出た（`defRPr.sz`、`defRPr.color.srgb`、`runs.*.b`、`borders.l.fill.type`、`borders.r.fill.type`/`stops`）。
  - slide number の `defRPr` を sz 4800 と赤に
  - `fld/rPr@b` を 1 に
  - `lnL` の `noFill` を削除
  - `lnR` を `gradFill` に置換

  `harness.test.mjs` の dump 変異テスト（矢印 head/tail を含む）も `PYTHON` を指定して 3/3 pass。CI の ci.sh も `PYTHON` を渡している。
- m1: 解消。
  - `probe` は `createPptxGenJS` の省略可能な第 3 引数。`package.json` の `exports` は
    `./pptxgenjs`（`pptxgenjs-node.js`/`pptxgenjs.js`）と bundle だけで、どのエントリも `probe` を渡さない。
    `src/pptxgenjs/index.mjs` は exports に無く、パッケージ経由では到達できない。
  - `createPptxGenJS.length` は 1 のままで、既存の呼び出しは変わらない。
  - 手元の probe で、コンストラクタ直後に `probe` が slide 数 0 を返すことを確認した。
  - #948 の autoPage は同じ `slides` 配列に `push` する（#948 の `index.mjs` 差分）。このため ours 側の index と総数に
    autoPage のスライドが数えられ、`outputIds` の `N.k` は upstream と同じ規則で付く。
- m2: 解消。モジュールの拒否は phase（`setup`/`demo`/`exception`）ごとに別の理由で表示される。
  slide の get での拒否は feature も記録する。
- m3: 解消。
  - dump が `rtl`（段落と presentation）、theme の major/minor フォント、色の修飾子、pic の fill、`tableStyleId` を読む。
  - `pres.theme.headFontFace` は M1、`titleFontFace` は unsupported に分類される（単体テストあり）。
- n1: 解消。すべての part を、先頭の `<`（BOM と UTF-16 を考慮）で XML と判定して DTD を検査する。

## 修正が持ち込んだ変更の判定
- `pres.theme` を contract に追加したこと: 問題無し。
  - 実行時の検査は `index.mjs:311-363` の独自の `themeKeys` で、contract を読まない。受け入れるキー
    （`headFontFace`/`bodyFontFace`）も、それ以外のキーの拒否（`UNSUPPORTED_OPTION`）も変わらない。
  - 互換表の追加行は M1 unit 4 の記述と一致する。load した deck では §4 どおり theme 全体を拒否する（`check(!loaded…)`）。
  - 既存の挙動を表と分類に書き出しただけなので、ハーネスの PR で入れてよい。ADR の note にも記録されている。
- 差 9（slide number の書式が、upstream では `lstStyle` の `defRPr`、ours では `fld` の `rPr`）と
  差 10（下罫線の `cap`/`cmpd` と `headEnd`/`tailEnd type="none"` が upstream にだけある）: 本物。
  - upstream の出力 XML に実在する（round 1 で確認した `tcPr` と slide number の `sp`）。
  - CI の緑の `--check` が、生成されたスコアボードの差分行と一致している。
  - 値は同じで、書く場所だけが違う。描画に効くかどうか、known-differences に入れるかは owner の判断（Open question 2）。

## Findings
### n1（nit）: theme のキーが 2 か所に重複している
- 根拠: `index.mjs` の `themeKeys` と、contract の `pres.theme` が別々に定義されている。ほかの API は
  `normalize.mjs` が `contracts` を読むので、theme だけ表と実装が食い違いうる。
- 修正案: `themeKeys` を `contracts['pres.theme']` から取る（follow-up でよい）。

### n2（nit）: ours のエントリを再実装している
- 根拠: `run-demo.mjs` は ours の構築を `src/pptxgenjs.js` と同じ手順で再実装しており、エントリが変わると乖離しうる。
- 修正案: 乖離を防ぐコメントか、共通化。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
