# PR #262 レビュー（Opus, round 1）

対象: fix/xlsx-chart-excel-defaults @ d44cfca218f52b4c3676a82b3434a4d5574f571e

## 結論（先に）
足した要素（軸の `c:delete val="0"`、`c:varyColors`、`c:dLbls` の 6 フラグ）は、同梱の
`reference/ecma-376-transitional-xsd/dml-chart.xsd` と照らしてすべてスキーマ順どおり。ワークシート上のグラフ（P5e-1）と
グラフシート（P5e-2）は同じ `template::chart_part` を通るので、両方に効いている。系列レベルのラベルは、呼び出し側が
指定したフラグだけが `1` で、意味は以前と同じ。Blocker と Major は無い。
ただし、Issue #260 の受け入れ条件のうち「Excel が保存し直した fixture との比較テスト」は未達（m1）。
マージは VM の Excel で確認してからにする。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- XSD との順序照合（`dml-chart.xsd`）:
  - `EG_AxShared`: axId, scaling, **delete**, axPos, … → catAx/valAx とも `scaling` の直後、`axPos` の前に置かれている。
  - `EG_BarChartShared`: barDir, grouping, **varyColors**, ser*, **dLbls** の後に `CT_BarChart` の gapWidth?/overlap?/axId。
    積み上げの `overlap` は `dLbls` の後なので正しい。
  - `EG_LineChartShared` / `CT_LineChart`: grouping, varyColors, ser*, dLbls, …, marker, axId → 正しい。
  - `EG_AreaChartShared`、`EG_PieChartShared`（varyColors, ser*, dLbls, firstSliceAng）、`CT_ScatterChart`
    （scatterStyle, varyColors, ser*, dLbls, axId）→ どれも正しい。
  - `CT_DLbls` → `Group_DLbls` → `EG_DLblShared`: showLegendKey, showVal, showCatName, showSerName, showPercent,
    showBubbleSize の順。`data_labels` の配列がこの順で、numFmt/spPr/txPr/dLblPos は書かないので前置要素との衝突も無い。
- manual check（`xlsx_manual_check`）の 44〜49 と 51 を生成し、`plotArea` の子の並びと値を出力して確認した。
  46 の系列ラベルは showVal=1 のみ、47 の系列ラベルは showPercent=1 のみ、グラフレベルの `dLbls` は 6 つとも 0、
  円は `varyColors=1`、それ以外は `0`、散布図の 2 本の valAx を含むすべての軸に `delete=0` があった。
- 系列の `dLbls` はグラフレベルの `dLbls` より優先されるので、グラフレベルを全部 0 にしても、指定したラベルは消えない。
  フォールバック（category も percent も無いときは showVal=1）は以前と同じ。
- `assert_same_structure` で除いているのは、値が `0` の既定値とグラフレベルの `dLbls` だけ。系列レベルで `1` のフラグは
  引き続き RX と比べている。除いた要素は `validate_chart` / `validate_labels` が型付きビューで 6 種類すべてについて確かめる。
- `cargo test -p ooxml-xlsx --all-features --test charts`: 38 passed、2 ignored。
- 既存グラフを編集する経路は、テンプレートの出力を読み直さない（`dLbls`/`varyColors`/`delete` を読むのは
  `src/charts/template.rs` だけ）ので影響は無い。生成物で増えたのはアクセサだけで、既存の公開名は変わっていない。
- open な PR で同じファイルに触るものは無い（#270 は Edit Journal、#196 は docx の ADR）。

## Findings

### m1（Minor）: Issue #260 の受け入れ条件「Excel が保存し直した fixture との比較」が未達
- 根拠: PR 本文の Status に「Excel での確認待ち」とあり、fixture と比較テストは無い。`majorTickMark`/`minorTickMark`
  などを足すべきかも未判断。Issue の規定（Excel が無ければ Claude が VM で確認する）に沿った未達で、コードの誤りではない。
- 修正案: マージ前に、Claude が VM の Excel でケース 44〜49 と 51 を確認する。描画に差があれば、Excel が保存し直した
  `chart1.xml` を fixture にした比較テストと、要る目盛り要素の追加を follow-up のタスクとして Codex に渡す。

### m2（Minor、既存・この PR の範囲外）: マーカー付き散布図の系列で `c:marker` が `c:spPr` より前に出る
- 根拠: `push_scatter_series`（template.rs 195 行付近）は tx → marker → spPr の順に書く。`CT_ScatterSer` は
  `EG_SerShared`（idx, order, tx, **spPr**）の後に **marker** が来るので、スキーマ順に反する。マーカーを指定しない
  既定の出力（ケース 48）では起きない。#260 の観察では Excel は修復なしで開いたが、厳密な検証器では失敗する。
  コメントは rust_xlsxwriter の順をそのまま写している。
- 修正案: follow-up で spPr → marker の順に直し、マーカー付き散布図の要素順をテストで固定する（RX 比較では差として許す）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）。マージは m1 の VM 確認が済んでから。
