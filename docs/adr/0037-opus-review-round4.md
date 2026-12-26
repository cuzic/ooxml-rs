# ADR-0037 レビュー（Opus, round 4）

対象: `plan/pptxgenjs-compat-adr` @ `d7f1875591c33fa1e8e0ac83f49ddcbac45a87f5`（PR #690, draft 4）

PptxGenJS は tag `v4.0.1`（`3c9ec1b6`）の `src/` と `demos/modules/` を読んで確かめた（実行はしていない）。

## 結論（先に）

round 3 の M1 は、方針としては解消した。見出しの表を M1 に入れ、M1 のスコアに入るスライドを列挙し、
条件 7 を M1 で回す方法も書かれた。13 か所の見出しの `addTable` の位置と、それが使うオプション
（`enums.mjs:19, 29-33`）はソースと一致する。ただし見出し表の**出力の規則**に、ソースと合わない点が 1 つある。
`colW` を配列で渡すと上流は既定幅（`gen-objects.ts:903`）を使わず、フレームを「スライド幅の 75% × 1 inch」で書く。
ADR はここで既定幅が効くとしており、そのまま実装すると M1 の 10 枚すべてで表フレームの寸法がダンプと食い違う。
10 枚の一覧も、§ "Milestones" の M1 の `addImage` の範囲と照らすと `demo_image` の 3 枚が外れる（m2）。
converged: no（Major 1）。

## 前ラウンドの解消状況

- M1（M1 のデモのスライドが 0 枚）: 方針は解消。見出し表を M1 に入れ（Q8 で owner に確認）、スライドの一覧と
  条件 7 の M1 での回し方が入った。見出し表の 13 か所（`demo_text.mjs:31, 115, 223, 333, 432, 470`、
  `demo_shape.mjs:40, 125`、`demo_image.mjs:37, 193, 246, 283, 304`）は、どれも
  `[[{ text, options: BASE_TEXT_OPTS_L }, BASE_TEXT_OPTS_R]], BASE_TABLE_OPTS` の形で、ソースと一致する。
  `demo_text` 04 の `outline`/`glow`（`:404, 416`）と `demo_shape` の `CUSTOM_GEOMETRY`（`:47, 149`）も正しい。
  ただし新しい M1 と m1–m3 を参照。

## Findings

### M1（Major）: 見出し表のフレーム寸法の規則がソースと違う（既定幅は効かない）
- 根拠: `BASE_TABLE_OPTS = { x: 0.5, y: 0.13, colW: [9, 3.33] }` で `w` は無い。`addTableDefinition` の幅の計算は
  `if (opt.colW) {…} else if (opt.w) {…} else { 既定幅 }`（`src/gen-objects.ts:877-904`）。`colW` が列数と同じ長さの
  配列なら最初の分岐で何もせず、`opt.w` は未定義のまま残る。既定幅（`:903`）は通らない。export では `cx` の初期値が
  `getSmartParseNumber('75%', 'X', …)`（`src/gen-xml.ts:109`）、`cy` が `0` で、`options.w`/`h` が無いのでそのまま使われ、
  フレームは `<a:ext cx="{スライド幅の 75%}" cy="{cy || EMU}">` = LAYOUT_WIDE なら 9,144,000 × 914,400（`gen-xml.ts:180`）になる。
  列幅は `inch2Emu(colW[i])`（`:195`）で、合計 12.33 inch（11,274,552 EMU）。フレームの幅は列の合計と一致しない。
  ADR の § "Milestones" は「省略したオプションの既定（table font 12 pt、**the default width `src/gen-objects.ts:903`**、row
  height 0）は M2 と同じに適用」とする。ダンプは表フレームの位置と寸法を ±1 EMU で比べるので、既定幅（`floor(13.33 − 1) = 12`
  inch）や列幅の合計でフレームを書く実装は、M1 の 10 枚すべてで不一致になる。
- 修正案: 見出し表の規則に「`colW` 配列があり `w` が無いとき、フレームは `cx` = 取り込んだレイアウト幅の 75%、
  `cy` = 914,400（`h` が無いとき）。グリッドは `inch2Emu(colW[i])`。既定幅（`:903`）は `colW` も `w` も無いときだけ」と書く。
  これを再現するか、frame の寸法を known difference にするかを決め、条件 2 にこのケースを足す。

### m1（Minor）: 見出し表の罫線の `pt` は文字列で、上流はそれを捨てて既定の 1 pt を使う
- 根拠: `BASE_TEXT_OPTS_L.border[2] = { pt: "1", color: "CFCFCF" }`（`enums.mjs:29`、R 側も同じ）。上流は
  `pt: typeof … === 'number' ? … : DEF_CELL_BORDER.pt`（`src/gen-objects.ts:810`）なので、文字列の `pt` は値に関係なく 1 pt になる。
  ADR の表は `{ pt, color }` とだけ書く。`pt` を数値に限る実装なら M1 の全見出しが拒否され、文字列を数値に変換する実装なら
  `pt: "2"` で上流（1 pt）と食い違う。
- 修正案: `pt` に許す型と、文字列のときの扱い（上流どおり 1 pt にする、または `"1"` だけ受ける）を書き、テストを付ける。

### m2（Minor）: 10 枚の一覧が M1 の `addImage` の範囲と合わない
- 根拠: § "Milestones" の M1 の `addImage` は「PNG/JPEG/GIF/SVG, `sizing`, `rounding`, `transparency`, `altText`, links」。
  ところが `demo_image` 01 は `objectName`（`demo_image.mjs:57`）、04 は画像の `rotate`（`:292-294`）、05 は画像の `shadow`
  （outer と inner、`:316, 324, 332`）を使う。contract を Milestones の表どおりに作れば、この 3 枚は M1 ではなく、M1 の
  スコアは 7 枚になる。ADR は「記録した分類が正、食い違いは一覧か contract を直す」としているので自己修正はできるが、
  どちらを直すかが決まっていない。
- 修正案: 画像の `rotate`、`shadow`、`objectName` を M1 の `addImage` に加える（`addShape` には既に rotation と shadow がある）か、
  一覧で `demo_image` 01/04/05 を「no」にする。

### m3（Minor）: 見出し表の `colW` の換算と、長さが合わないときの扱いが書かれていない
- 根拠: `colW` は 100 の規則を通らず常に `inch2Emu`（`src/gen-xml.ts:195`）。列数と長さが違うと上流は警告して `colW` を捨てる
  （`src/gen-objects.ts:895-898`）。長さ 1 の配列は「全列に同じ幅」の意味になる（`:891-894`）。ADR の表は「数値の配列」とだけ書く。
- 修正案: 「`colW` は常に inch、長さは列数と同じ（それ以外は `INVALID_VALUE`）」と書く。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
