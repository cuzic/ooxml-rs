# PR #228 レビュー（Opus, round 1）

対象: impl/xlsx-phase5e2-chartsheet @ 465122563d1c1bd28e1ec74376c4b4c48bb750bc

## 結論（先に）
グラフシートの追加そのもの（パート・関係・CT・`sheetId`/`rId` の high-water・RX との構造一致・拒否のバイト一致・
StalePlan と post-apply の fault・既存の改名/移動/削除との連携）は、プローブでも正しく動いた。
ただし既定の `CalcPolicy::StripDependentCaches` のもとで、グラフシートの追加が `SHEETS()`/`SHEET()` の
古いキャッシュを残す（M1）。公開 API が約束する「どの読み手も古い値を見ない」に反し、`Ok` で黙って誤る。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。PR #193 の教訓（ST_Xstring、スキーマ外要素、列全体参照）は共有経路のままで、
タイトル `T & <x> "q"` は正しくエスケープされ、ooxmlsdk で解析できた。

## Findings

### M1（Major）: 既定ポリシーでグラフシートを追加しても SHEETS()/SHEET() のキャッシュが消えない
- 根拠: `crates/ooxml-xlsx/src/sheet_ops/mod.rs:724-726` が、グラフシートのときだけ
  `invalidate_structural(..., strip_caches = false)` を呼ぶ。既定の `StripDependentCaches` でも strip されず、
  `fullCalcOnLoad` だけが付く。プローブ（RX で `B1 = SHEETS()`（結果 1）、`B2 = SHEET(Sheet1!A1)`（結果 1）を
  持つ 1 シートのブックを作り、`add_chart_sheet("Plot", .., 0)` して保存・再読込）:
  - `add_sheet("Plot", 0)` では `<c r="B1"><f>_xlfn.SHEETS()</f></c>`。キャッシュは消える。
  - `add_chart_sheet("Plot", .., 0)` では `<c r="B1"><f>_xlfn.SHEETS()</f><v>1</v></c>` と
    `<c r="B2"><f>_xlfn.SHEET(Sheet1!A1)</f><v>1</v></c>` が残る。正しい値はどちらも 2
    （Excel の SHEETS と SHEET はグラフシートも数える）。
  - `workbook.rs:81` の `CalcPolicy::StripDependentCaches` は「no reader ever sees a stale cell-formula value」と
    約束している。LibreOffice、calamine、pandas は古い 1 を読む。これは `Ok` での黙った誤りに当たる。
    §7.4 は「ADR-0009 §4 を使う」としており、§4 と §12 は 3-D 参照と SHEET/SHEETS の呼び出し元のキャッシュを消す。
  - 一方、Test oracle 1 の chart sheet 行と Issue #194 の局所性条件は、ワークシートの変更を許していない。
    両者が衝突している。PR は局所性を選び、ADR-0017 の注記（`docs/adr/0017-xlsx-phase5-objects.md:1207`）に
    書いたが、Open questions には上げていない。ポリシーの約束を破る判断なので、実装で決めずに止めるべきだった。
- 修正案: `StripDependentCaches` のときは `add_sheet` と同じく strip する（`invalidate(...)` を共有し、
  `strip_caches` 引数をなくす）。P5e-2 の注記と Test oracle 1 の chart sheet 行に、table 行と同じ
  「other sheets with dependents (`v`/`is` removed only)」を足す。回帰テストとして、上のプローブ
  （既定ポリシーでは strip、`KeepStaleCaches` では保持と `fullCalcOnLoad`）を付ける。局所性を優先したい場合は、
  owner の判断として Open questions に上げる。そのときは少なくとも既定ポリシーで黙って古い値を残さないこと。

### m1（Minor）: app.xml の Charts ブロック新設が ADR-0009 §11 と食い違い、位置も Excel の順と違う
- 根拠: `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:142-152` は、最初のグラフシートを足すときに `Charts` ブロックを
  **末尾に** 作る。ADR-0009 §11 は「blocks are never created」「the first chart sheet ⇒ app.xml 全体を触らない」と
  定めており、この変更は ADR-0017 の注記にしか書かれていない（ADR-0009 側に参照が無い）。
  プローブ（RX で定義名と Print_Area を持つブック）では、HeadingPairs が
  `Worksheets 1, Named Ranges 2, Charts 1` になった。Excel が書く順は `Worksheets, Charts, Named Ranges`。
  件数とタイトルの対応は一貫しており、Excel は保存時に作り直すので害は小さい。
  テストも、「Named Ranges がある app.xml」と「既にグラフシートがある app.xml」を検査していない。後者は
  プローブ（`WithChartSheet.xlsx` に追加 → `Charts 2`、タイトルはブック順で `Plot, Chart2`）で正しく動いた。
- 修正案: Charts は Worksheets ブロックの直後に挿入する（無理なら PR 本文に書く）。ADR-0009 §11 に
  P5e-2 の注記への参照を一行足す。上の 2 つのケースのテストを足す。

### m2（Minor）: 既存のグラフシートの削除が解禁されたが、記録とテストが無い
- 根拠: `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1564-1570` で、`delete_sheet` は入力ファイルにもともとあった
  グラフシートも削除するようになった。これまでは `NotAWorksheet` を返していた。ADR-0009 §1 の「Deleting a chart sheet follows §5」と
  整合はするが、公開 API の挙動変更なのに、PR 本文にも P5e-2 の注記にも書かれていない。テストは自作のグラフシートの
  削除だけ。プローブで `WithChartSheet.xlsx` の `Chart2`（pivot chart）を削除すると、chartsheet・drawing・chart・
  rels・CT が残らず、app.xml の Charts ブロックも消え、再読込できた（挙動は正しい）。
- 修正案: 注記か PR 本文に挙動変更として書く。第三者ファイルのグラフシート（できれば pivot chart の付いたもの）を
  削除する回帰テストを 1 本足す。

### m3（Minor）: LibreOffice ケース 50 の `pdf_text` は検査されない
- 根拠: `tools/lo-check/check.py:227` で、XLSX の分岐は PDF の検査より前に `return` する。そのため
  `tools/lo-check/expected.json:705` の `"pdf_text": ["Regional sales"]` は CI で検査されない。PR 本文の
  Open questions で開示済みで、手元では確認したとある。受け入れ条件「PDF にタイトルが出る」は、CI では担保されていない。
- 修正案: follow-up の Issue で、ハーネスが XLSX でも `pdf_text` を見るようにする（このエントリはそのまま使える）。

### n1（nit）: 確認済みの挙動にテストが無い
- `worksheet_by_name("Plot")` がグラフシートで `NotAWorksheet` を返すこと、グラフの系列がグラフシートを参照すると
  `NotAWorksheet` になり、保存結果がバイト単位で不変なこと、同じセッション内の `insert_chart` と番号が
  衝突しないこと（chart1 → chart2（グラフシート）→ chart3）を、プローブで確かめた。いずれも回帰テストにしておくとよい。

## 確認して問題が無かったこと
- 拒否は無変更: 重複名、不正名、範囲外の position、存在しないシート、`InvalidChart`（PR のテスト）に加えて、
  `IterativeCalculation`（`iterate="1"` と `SHEETS()`）と、グラフシートを参照する系列（`NotAWorksheet`）でも保存結果はバイト単位で同一。
- 中間位置への挿入: `activeTab` 2→3、`_xlnm.Print_Area` の `localSheetId` 2→3。そのあと hidden にして移動しても整合する。
- 改名: 参照元を `Bob's` に改名すると、グラフシートの chart の `c:f` が `'Bob''s'!$A$1:$A$3` に書き換わる。参照元を削除すると `#REF!` になる。
- 名前のエスケープ: `A&B's <c>` が workbook.xml と app.xml で正しくエスケープされる。
- 削除→再追加: `sheetId` 3 と `rId6`（high-water）、パート番号は sheet2/drawing2/chart2、その後の `insert_chart` は drawing3/chart3。再読込でぶら下がりは無い。
- 生成 XML: chartsheet の子の順（`sheetPr, sheetViews, pageMargins, drawing`）は CT_Chartsheet の順に合う。
  drawing は `absoluteAnchor` 1 つで、`cNvPr id="2"`。chart に `c:printSettings` は無い。
- 他の open PR（#196〜#236）と、触るファイルは重ならない。CI は 8 ジョブすべて緑。コーパス件数と 5 つの変異の結果は PR 本文の記載を採用した。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
