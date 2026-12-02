# PR #228 レビュー（Opus, round 2）

対象: impl/xlsx-phase5e2-chartsheet @ a054c2ef95855dc5a10d39fa29726ecebaeffdf2

## 結論（先に）
round 1 の M1・m1・m2・m3・n1 は、修正コミット ceb2e559 でどれも直った。プローブで挙動を確かめた。
グラフシートの追加は `add_sheet` と同じ `invalidate` を通り、どのポリシーでも、どの位置でも、ワークシートの結果が
`add_sheet` とバイト単位で一致する。main の取り込み（a054c2ef）の衝突解消も正しい。
新しい指摘は nit 2 件だけ。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`invalidate_structural` と `strip_caches` 引数がなくなり、`add_sheet_part` は両方の種類で `invalidate` を呼ぶ。プローブは下に書いた。
- m1: 解消。Charts は Worksheets の直後に入り、HeadingPairs と TitlesOfParts の対応が保たれる。ADR-0009 に post-acceptance note がある。
- m2: 解消。ADR-0017 の P5e-2 注記と PR 本文に書かれた。POI の `WithChartSheet.xlsx` から Chart2 を削除する回帰テスト（パート・CT・関係の残存なし、app.xml は Worksheets 6）がある。
- m3: 解消。`check.py` の xlsx 分岐にあった早期 `return` が消え、`pdf_text` が評価されるようになった。
- n1: 解消。`worksheet_by_name` の `NotAWorksheet`、グラフシートを指す系列の拒否とバイト一致、削除をはさんだ採番（chart1, chart3, chart4）のテストがある。

## Findings

### n1（nit）: 和文の app.xml に英語の "Charts" ラベルが入る
- 根拠: RX のブックの app.xml のラベルを `ワークシート` と `名前付き一覧` に書き換えて `add_chart_sheet` すると、
  HeadingPairs は `ワークシート 3, Charts 1, 名前付き一覧 2` になる。件数と順序は正しい。Excel は保存時に作り直すので、害は無い。
- 修正案: 対応不要。気になるなら、ADR-0009 の注記に「新設ラベルは英語の `Charts`」と一言足す。

### n2（nit）: PR 本文の m3 の行がケース番号の変更を反映していない
- 根拠: 「指摘 → 修正」の表の m3 の行に「ケース 44–50」とある。取り込み後、グラフシートのケースは 51 になり、50 はテーブル名変更のケースになった。
  Status 欄には番号の変更が書かれている。
- 修正案: 「44–49 と 51」に直す（任意）。

## プローブの記録
- M1（同じ経路で、同じ結果になるか）: 2 シートのブックを使った。Sheet1 に `SHEETS()`、3-D の `SUM(Sheet1:Sheet2!A1)`、その依存先の `C1+1`、
  無関係な `A1*2` と `t="str"` の数式を置き、Sheet2 に `SHEET()` と `A1+1` を置いた。`StripDependentCaches`・`KeepStaleCaches`・`Deferred` のそれぞれで、
  位置 0・1・2 に `add_sheet` と `add_chart_sheet` をした。両シートの XML と `calcPr` は、9 通りすべてで一致した。
  既定のポリシーでは SHEETS、3-D、SHEET、それらの依存先の `v` が消え、無関係な `A1*2` と `"x"&A1` のキャッシュは残り、`fullCalcOnLoad="1"` が付く。
  `KeepStaleCaches` では値が残り、`fullCalcOnLoad` だけが付く。経路の違い（`finish` と `apply_registry_edit`）も見た。
  `finish` は共有文字列の count を更新せず、calcChain にも触れないので、2 つの経路の結果は変わらない。
- 拒否は無変更: `iterate="1"` のもとでは、Strip でも Keep でも `IterativeCalculation` を返し、保存結果は入力とバイト単位で同一。
  そのあと重複名で拒否しても同一。系列が存在しないシートを指すとき（`NoSuchSheet`）と大文字小文字違いの重複名（`DuplicateSheetName`）も同一。
  `ChartSheet::prepare` と名前の検査は `invalidate` より前にあり、`invalidate` の拒否は staged clone だけを汚す。
- m1: Worksheets 3（Print_Area と定義名あり）のブックに、位置 0・2・3 で追加した。結果はどれも
  `Worksheets 3, Charts 1, Named Ranges 2` で、タイトルは `Sheet1..3, Plot, Sheet2!Print_Area, SalesData`。size は 6 と 6。
  続けて改名・2 つ目のグラフシートの追加・1 つ目の削除をすると、`Charts 1`（Plot2）と `Renamed!Print_Area` になった。
  Worksheets だけの app.xml では、追加で Charts が末尾に作られ、削除でそのブロックごと消える（size 4→2）。
  既にグラフシートがある app.xml と app.xml の無いファイルは、PR のテストで確かめた。
- m3: LibreOffice が手元に無いので、`check.py` を読み込み、soffice と pdftotext を stub に置き換えて `check_content` を呼んだ
  （xlsx、`pdf_text: ["Regional sales"]`）。新しいコードでは、正しい文字列で通り、`Regional salez` に変えると `missing text` で落ちた。
  修正前（ceb2e559^）のコードでは、どちらも通った。もう 1 つの変更 `expected["pdf_text"] if … else expected["text"]` は、
  `.get` の既定値の先行評価で起きる KeyError を避けるもので、docx/pptx の判定は変わらない。弱くなったエントリは無い。
  a054c2ef の LibreOffice ジョブでは content が 174/0 で通っており、xlsx の `pdf_text` 7 件（44–49、51）も含まれている。
- main の取り込み（`git show --remerge-diff a054c2ef`）: main のケース 50（`50-p7c-table-renames.xlsx`）はそのまま残り、グラフシートは 51 に移った。
  保存名、CHECKLIST の文、`outs` の一覧、`expected.json` のキーと XPath、`tests/oracle/comments.py` の参照が、どれも 51 にそろっている。
  `50-p5e2` はどこにも残っていない。`expected.json` の xlsx のキーに重複は無い（22〜35 の番号が重なっているのは main からのもの）。
  XPath はそれぞれのケースに付いたまま、入れ替わっていない。

## 確認して問題が無かったこと
- ADR-0017 の Test oracle 1 の chart sheet 行と P5e-2 の注記が、M1 の決定（`add_sheet` と同じ除去）に書き換わっている。
- CI は a054c2ef で全 9 ジョブ緑（CI 46891387815、LibreOffice 46891387814）。
- 他の open PR（#196, #230, #252, #256, #257, #258）は `sheet_ops/` に触れていない。#258 は `tools/lo-check/expected.json` に
  pptx のエントリ（`"text": []`、`pages` なし）を足すだけで、xlsx のキーやケース番号、`check.py` とはぶつからない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
