# PR #962 レビュー（Opus, round 1）

対象: impl/pptxgenjs-harness-diffs @ 19b6de6c39c81cb5db39a88b74c29d195694d7cc

## 結論（先に）
直した 6 件（2+10、3、5、6、8）は上流の条件どおりに写されている。pptxgenjs@4.0.1 と ours を同じ
オプションで動かし、dump.py と `compare()` で比べると、テキストの線・フォント・bullet・表の罫線・スライド番号は一致した。
ただし known の 4（`endParaRPr`）は、文字のある段落でも描画を変える差を隠している。
3 の修正は、読み込んだテンプレートのプレースホルダーにも無条件で効くので、既存の出力が変わる。
converged: no（Major 2）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確かめたこと（問題なし）
- known はフィールド単位で外れる。スライド全体は外れない。スライド番号の書式（9）は値が違えば `runs.*.font.*` / `runs.*.sz` で fail する（手で書き換えた dump で確認）。
  - 対象外の `defRPr` を持つ場合は外れない。スライド番号以外（type≠13）にも効かない。
  - 各 known 項目には上流の file:line が付いている。
- 上流と ours で同じオプションを使った 19 ケースの比較（下記以外は差 0）:
  - addText: 線なし、`line {width,color}`、`{width:0}`、dash 付き
  - フォント: run ごとの fontFace と shape の fontFace
  - bullet: true、number、false、indentLevel のみ、shape の bullet
  - 表: 罫線なし、table の border
  - slideNumber: color のみ、fontFace と fontSize、指定なし
  - 色だけの line は ours が `UNSUPPORTED_OPTION` で拒否する。plan に何も記録されない（main と同じ）。
- `set_cell_edge_full`:
  - ADR-0012 note あり。
  - `CellNotFound` / `ValueOutOfRange` で byte-identical（tables.rs）。
  - 隣のセルの辺を書かない（(0,1) の lnL を書いても (0,0) の lnR は残る）。
  - 既存の `set_border` / `set_cell_edge` / `set_borders` は `full=false` で出力が変わらない。
- plan の line:
  - `{}` を受け付け、`w` と `solid` の両方がある既存の形はそのまま通る。
  - 部分的な線の拒否 6 件は base と byte-identical（harness_diffs.rs）。
  - wasm 内で `Line` を使うのは shape の線だけ。表の罫線は別の型 `BorderLine` なので影響しない。
- マージコミット e4c5dbcc の remerge-diff:
  - ADR-0037 は note の並べ替えだけ（仕分けの note は本文が同一）。
  - ほかに auto-page.mjs の padding 段落と model テスト 1 件の変更がある。どちらもコミットメッセージに書かれた追従で、問題なし。
- 手元で回したもの:
  - build.sh
  - `cargo test -p ooxml-pptx --test tables`（29 pass）と `-p ooxml-pptx-wasm --test harness_diffs`（5 pass）
  - harness.test.mjs 4 pass
  - `scoreboard.mjs --check`（M1 3/4、all 3/81）

## Findings

### M1（Major）: known 4（`end-paragraph-run-properties`）は、文字のある段落でも行の高さの差を隠す
- 根拠:
  - 上流は段落記号のサイズを行の高さに効かせないために `endParaRPr sz` を書いている。PR が出典に挙げる行のコメント（`src/gen-xml.ts:1308-1309`）がそう書いている: "(ISSUE#20, ISSUE#193): Add 'endParaRPr' with font/size props or PPT default (Arial/18pt en-us) is used making row 'too tall'/not honoring options"。表のセルは、文字があっても常に書く（1311-1319）。
  - PowerPoint は、段落の最後の行の高さに段落記号のサイズも含める。
  - 実際の出力（demo_text のスライド 5 と 6。M1 で pass になったスライド）:
    - 上流: 12 pt の段落に `<a:endParaRPr lang="en-US" sz="1200" dirty="0"/>` を書く。
    - ours: 同じ段落に `endParaRPr` が無い。段落記号は `presentation.xml` の `defaultTextStyle/lvl1pPr/defRPr sz="1800"` を継承し、最後の行が 18 pt の高さになる。
  - 手で書き換えた dump: 文字のある段落で上流 `endPara {sz:1200}`、ours `endPara {sz:4800}` にしても差 0（スライドは pass）。
  - 「描画と意味が変わらない差だけを known にする」という owner の基準に反する。Q1 の判断（空の段落だけ比較する）はこの前提を確かめていない。
- 修正案:
  - ours が上流の条件どおりに `endParaRPr sz` を書く。
    - 表のセル: shape か table の fontSize があるとき。
    - テキスト: run か shape の fontSize があるとき（`reqsClosingFontSize`）。
  - known は、描画に効かない属性（`lang`/`dirty`。dump.py は読まない）に絞るか、`endPara.sz` を比べる規則にする。
  - M1 の 3 スライドが pass のままであることを確かめる。

### M2（Major）: bullet の無い段落の `buNone`/`marL=0`/`indent=0`（差 3）が、読み込んだテンプレートのプレースホルダーにも無条件で入る
- 根拠:
  - `normalize.mjs` の `textObject` は、どの段落にも `finishBullet` を無条件で呼ぶ。
  - ADR-0037 §4 の拡張 `addText(…, { placeholder })` で `load` したデッキの本文プレースホルダーに入れた文字は、これまでレイアウトの bullet と字下げを継承していた。
    - M1 unit 7 の note（ADR-0037 1040-1042 行）が、これを known difference として明記している。
  - この PR の後は、テンプレートの bullet が黙って消える。`bullet: true` を渡しても、テンプレートの bullet ではなく上流の既定の `•`/342900 になる。
  - owner の判断は、blank デッキでハーネスが見つけた M1 の差についてのもの。読み込んだデッキのプレースホルダーは上流に対応するものが無く、判断の範囲外。
  - この変更は note にもテストにも無い（model テスト「placeholders are selected by type, idx or name」は段落の書式を見ていない）。
- 修正案: 次のどちらか。
  - 読み込んだレイアウトのプレースホルダーを対象にした段落では、bullet が未指定のとき既定値を入れない（いまの継承を保つ）。テストを足す。
  - いまの挙動を残すなら、owner の判断を取って ADR-0037 に note を書く。

### m1（Minor）: 新しい known 規則の条件の一部が、テストで守られていない
- 根拠: 次の手書きの変異は、どちらも `harness.test.mjs` を通った（2 pass）。
  - `scoreboard.mjs` の `parents.every(hasText)` を `some` に変える。テストには、片側だけ文字がある段落のケースが無い。
  - `liftListStyle` の `name !== 'lvl1pPr'` の条件を外す。
- 修正案: 上流が空の段落で ours に文字がある段落のケースと、`lvl2pPr` の lstStyle のケースを足す。

### nit
- ADR-0037 の M1 unit 7 の note（1040-1042 行「paragraphs without a bullet option inherit instead of writing upstream's buNone」）が、新しい note と食い違う。新しい note に「M1 unit 7 の known difference を置き換える」と一言書く。
- この PR の範囲外で、main から変わっていない差（記録だけ）。どちらも描画は変わらない。
  - 線のある addShape: 上流は `prstDash solid` を書く（`src/gen-objects.ts:688`）。ours は書かない。
  - colspan の結合ダミーセル: 上流は `<a:tcPr/>`。ours は罫線と txBody を書く。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 2）
