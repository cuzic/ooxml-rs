# PR #988 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m2-harness @ 9d5513976be091aa6fb0c585b09f34e6e7f2dc57

## 結論（先に）

setup を通す方針、M2 の範囲の読み方、3 つの known のうち 2 つ、`merge-equal-runs`、`margin` の扱い、
`background.fill` の扱い、autoPage の section 規則は妥当で、上流 4.0.1 を実際に動かした結果とも合う。
ただし上流の「A.3」の再現と、autoPage のセル文字列の trim が途中までしか直っていない。どちらも呼び出しは
`Ok` になり、上流と見た目の違う出力を黙って書く（Major 2）。converged: no。

## 前ラウンドの解消状況

round 1 のため該当なし。

## 確認したこと（指摘なし）

- **`placeholder-obj-type`（重点 1）**: Major ではない。ECMA-376 Part 1 §19.3.1.36（`p:ph`）では `type` の既定値は
  `obj`。PowerPoint は layout の `obj` を master の `body` プレースホルダに対応づけ、文字の書式は `obj` も `body` も
  `p:txStyles/p:bodyStyle` から継承する。slide と layout の対応は、上流（idx のみ）と ours（`type="body"` と idx）の
  どちらも自分の中で一貫している（プローブ `obj`: 上流は layout も slide も `<p:ph idx="100"/>`、ours は両方
  `type="body" idx="10"`）。埋めたスロットは上流も ours も xfrm、prstGeom、塗り、線、bodyPr を書き直し、run の
  書式も slide 側にある。このため、スライドショー・印刷・サムネイルの描画は変わらない。違うのは編集画面の扱いだけ
  （m1）。もともと M2 unit 2 で受け入れた既知の差で、直すには `ooxml-pptx` の `PlaceholderKind` に obj を足す
  公開 API の変更が要る。
- **`placeholder-layout-name`**: 上流は layout のプレースホルダを全部 `Text 0` と名付ける（プローブ `obj`: 2 つとも
  `layoutName: "Text 0"`）。上流の dump ではこの値でスロットを区別できないので、無視しても失う検査はない。どのスロットかは、
  書き直した `rect` でまだ比べている。
- **`table-cell-word-runs` / `merge-equal-runs`**: dump を手で書き換えて `compare` に通した。書式の同じ run の
  境界だけが違う場合は通る。太字の位置の移動、一語だけの太字、一部だけの色、異なる link、空白の数の違いは、
  どれも fail する。表以外の text shape には効かない。本物の差は隠れない。
- **M2 の範囲（重点 2）**: M2 unit 2 の「Layout links and placeholder styling are outside this subset」は、その節の
  subset を述べた文。§ Milestones の M2 の行は `defineSlideMaster` のオプションを制限しておらず、
  「Refused in M1/M2」の一覧にも入っていない。よって「範囲内」と読むのは ADR の文言と整合する。
  許容範囲（§ Conformance の閾値、既存の known）は変わっていない。
- **上流との一致（重点 3、`pptxgenjs@4.0.1` を実行）**:
  - 既定レイアウトでの `addTable` の既定幅: margin なし 8,229,600、`margin: 1` 7,315,200、`[0.5,0.25,1,0.25]`
    8,229,600。上流と一致した。
  - `background: { fill, transparency }`: 上流と同じ `srgbClr FF0000` と `alpha 50000`。
  - autoPage の新しいページの section（S1・S2 があり、デッキの最後のスライドが S2 のとき、S1 のスライドから改ページ）:
    上流も ours も新しいページは S2。
  - 空のスロット: 上流は layout のすべてのプレースホルダに空の text shape を足す。ours が足すのは title と body だけ
    （PR に記載がある。ほかの種類は描画されない）。
- **拒否と §5（重点 4）**: 上流は `margin: 0` を黙って既定値に置き換え、`fill` と `color` を同時に渡すと `fill` が黙って勝つ。
  どちらも拒否するのは §5（「Nothing is silently ignored and no fallback」）に合う。拒否はレコードの前に起き、
  定義は登録されない。
- **Rust（重点 5・6）**: 変異ごとに `touch` してから `tools/heavy.sh` で `cargo test -p ooxml-pptx-wasm --test plan` を回した
  （baseline 53 pass）。作者の 4 件（`set_rect` の削除、リンクの拒否の削除、`adj` の拒否の削除、空プロンプト → `None`）は
  すべてテストで落ちた。5 件目として試した `validate_paragraphs` の削除は生き残った（m2）。拒否はどれも `Err` で、
  バイト列を返さないので byte-identical が成り立つ。
- node: `pptxgenjs-model` と `generated` は 189 pass、`harness.test.mjs` は 14 pass、`scoreboard.mjs --check` も通った
  （M1 10/10、全体 29/81、341/352、475/475）。

## Findings

### M1（Major）: A.3 の再現が 6 つの書式キーだけで、上流が黙って捨てる `bullet`、`lineSpacing`、`lineSpacingMultiple` を ours は書く

- 根拠: 上流の `addTextDefinition` の A.3（`dist/pptxgen.cjs.js:2533-2537`、`src/gen-objects.ts:1021-1026`）は、
  layout のプレースホルダの `options` をそのまま上書きで合成する。この `options` は、定義のときに `cleanOpts` が
  書き換えたものなので、`bullet: false`、`lineSpacing: null`、`lineSpacingMultiple: null`、`objectName: 'Text N'`、
  `line: {}` を含む（`:2529-2532, 2539-2542, 2575-2577`）。ours が合成するのは
  `align`、`valign`、`margin`、`color`、`fontSize`、`fontFace` だけ（`normalize.mjs` の `o = { ...o, ...style }`）。
  プローブ（書式付きの body スロットに `addText('hello', { placeholder: 'body', bullet: true, lineSpacing: 40 })`）の結果:
  上流は `<a:buNone/>` で lnSpc なし、ours は `<a:buChar char="•"/>` と `<a:spcPts val="4000"/>`。
  オブジェクト単位の `lineSpacingMultiple: 2` も、上流は捨て、ours は `spcPct 200000` を書く。run 単位の `bullet` と
  `lineSpacing` は上流でも効く（A.3 はオブジェクトの options にだけかかる）ので、差はオブジェクト単位のものに限られる。
  書式なしの defined スロットでも同じになる。呼び出しは `Ok` のまま、箇条書きと行間が上流と違う。
  ADR の note は A.3 を「the slot winning」と書いているが、実装は A.3 の一部しか再現していない。
- 修正案: defined layout のプレースホルダに入れる `addText` で、オブジェクト単位の `bullet`、`lineSpacing`、
  `lineSpacingMultiple` を §5 に従って拒否する。上流が黙って捨てるので、`margin: 0` と同じ扱いになる（`objectName` も
  上流では `Text N` に置き換わるので、拒否するか既知の差にする）。スロットが指定した書式キーを呼び出し側も
  指定した場合も、上流は呼び出し側の値を黙って捨てる。これは拒否するか、§5 の例外として note に明記する。
  拒否を足すなら、デモ（`demo_master` 2・3、`demo_table` 9）の点数が変わらないことと、拒否で何も記録されないことを
  テストで確かめる。

### M2（Major）: autoPage のセル文字列の trim が 1 行の文字列だけで、複数行の文字列と run 配列は上流と違う空白を書く

- 根拠: 上流の `parseTextToLines`（`dist/pptxgen.cjs.js:917-951`、`src/gen-tables.ts:55-63,117-128`）は、文字列全体を
  `trim()` してから `\n` で分ける。run 配列では、`\n` を含まない各 run の text も `trim()` する。ours の `auto-page.mjs`
  は、`\n` を含まない文字列だけを削る。autoPage の表に次のセルを入れたプローブの結果:

  | セル | 上流 | ours |
  |---|---|---|
  | `'  x\ny  '` | `x` / `y` | `  x` / `y  ` |
  | `[{text:'Acc'},{text:' Col ',bold}]` | `Acc`、`Col` | `Acc`、` Col ` |
  | `[{text:'Acc '},{text:' Col'}]` | `AccCol` | `Acc  Col` |

  呼び出しは `Ok` のまま、先頭の字下げと run の間の空白が上流と違う。この PR は owner の規則（見た目が変わる差は直す）に
  従って 1 行の文字列の場合を直したが、note はほかの場合を「keep their spaces」とだけ書き、上流との差を記録していない。
- 修正案: 上流と同じく、複数行の文字列は全体を trim してから分ける。run 配列は `\n` を含まない各 run を trim する。
  空白だけの文字列 `' '` はそのまま残す。テストと note を合わせて直す。

### m1（Minor）: `placeholder-obj-type` の reason に編集画面の差が書かれていない

- 根拠: 描画は同じ（上の確認のとおり）。ただし `obj` のプレースホルダは、空のとき PowerPoint の編集画面に
  コンテンツ挿入のアイコンを出し、表・グラフ・画像も受け付ける。`body` はテキストだけを受け付ける。reason は
  「Both take the master's body text style」と書くだけで、この意味の差を書いていない。
- 修正案: reason と note の表に、編集画面での扱い（受け付ける内容とアイコン）だけが違い、スライドショー・印刷・
  サムネイルの描画は同じこと、M2 unit 2 で受け入れた差であることを書く。

### m2（Minor）: layout の paragraphs で `validate_paragraphs` を消す変異が生き残る

- 根拠: `deck.rs:879` の `validate_paragraphs(&slot.paragraphs, total, &q)?;` を消しても、`tests/plan.rs` は 53 件すべて通った。
  `defined_layout_formatted_prompt` の不正値は `sz: 50` だけで、これは `write_paragraphs` の側でも拒否される。
  `validate_paragraphs` だけが見る検査（run の text の改行、`endPara.lang` の空文字、33 個以上の tab stop）は、
  layout の経路でテストされていない。
- 修正案: `runs[0].text` に `"a\nb"` を入れるケースを足し、`InvalidPlan` で落ちること（バイト列を返さないこと）を確かめる。

### m3（Minor、既存、follow-up）: 名前付きレイアウトでの上流の既定幅は NaN になり、デモの LAYOUT_WIDE では margin の既定幅が比べられない

- 根拠: 上流の `addTable` の既定幅は `Math.floor(presLayout._sizeW / EMU - m[1] - m[3])`（`dist/pptxgen.cjs.js:2422`）。
  `pres.layout = 'LAYOUT_WIDE'` の setter（`:6794-6799`）が入れる `LAYOUTS[...]` には `_sizeW` が無い
  （`_sizeW` があるのは既定レイアウトと `defineLayout` だけ。`:7107, 7318`）。このため、デモの設定（`run-demo.mjs:284`）では、
  `w` と `colW` を省いた表を上流はフレーム `cx="0"`、列 914,400 ずつで書く。ours は 10,972,800 で書く
  （プローブ `tdef`、`tdefM`、`tm1c`、`tm025`）。ADR の M1 unit 11 follow-up の「On LAYOUT_WIDE … 10,972,800」は
  上流の実際の出力と合わない。この PR の変更ではないが、margin による既定幅が効くのは既定レイアウトと
  `defineLayout` のときだけになる。
- 修正案: この PR では直さない。follow-up の Issue で扱う（上流の欠陥として known にするか拒否するかを決め、M1 の note を訂正する）。

## 他の PR との干渉

open の #989（`impl/pptxgenjs-fill-type`）と `docs/adr/0037-…md` で衝突する（`git merge-tree`）。後からマージするほうで main の
取り込みが要る。main とは衝突しない。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 3 / nit 0）
