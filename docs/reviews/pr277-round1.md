# PR #277 レビュー（Opus, round 1）

対象: fix/xlsx-chart-excel-defaults-2 @ b8820a418a9d7aa9d19d583dd6068a97eed38c01

## 結論（先に）
出力される XML は `dml-chart.xsd` の順序どおりで、Blocker と Major は無い。`CT_Title` では tx → layout → overlay、`CT_Legend` では legendPos → layout → overlay → txPr（txPr は円グラフだけ）、`EG_AxShared` では numFmt と title の後、tickLblPos の前に majorTickMark → minorTickMark、`CT_ScatterSer` では tx → spPr → marker → dLbls → xVal → yVal の順になっている。ワークシート上のグラフとグラフシートはどちらも `template::chart_part` を通るので、修正は両方に入っている。`autoTitleDeleted` はタスク仕様の項目 3 どおり、出さずに Open questions に回してある。仕様にある 3 つの変異はテストで落ちる。ただし、overlay と目盛を**スキーマ順から外した位置**に置く変異はテストを通ってしまう（m1）。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。#262 round 1 の m2（散布図の marker が spPr より前に出る）は解消した。テンプレートの順序を読んで確かめ、`scatter_series_with_marker_follows_schema_order` で子要素の列も確かめた。

## Findings
### m1（Minor）: overlay と tickMark の位置を誤ってもテストが落ちない
- 根拠: 手書きの変異を 2 つ試し、どちらも `cargo test -p ooxml-xlsx --test charts` が 37 passed のまま通った。
  (a) `title_block` を `<c:overlay/><c:layout/>` の順にし、`push_legend` で overlay を legendPos より前に置く。
  (b) `cat_ax` で `tickLblPos → minorTickMark → majorTickMark` の順にする。
  理由は 2 つある。`explicit_excel_default` が RX 比較の前にこれらの要素を自分の側から取り除くこと、そして `assert_non_overlay` と validate_chart の目盛確認が `child()` で要素の有無と値しか見ないこと。グラフ XML の順序違反は Excel では修復ダイアログになる（#262 m2 と同じ種類の問題）。現在の出力は正しいので Minor とする。
- 修正案: validate_chart で、title・legend・catAx・valAx の子要素の local name 列が XSD の並び（CT_Title、CT_Legend、EG_AxShared + 軸ごとの後続要素）の部分列になっていることを確かめるヘルパーを足す。(a) と (b) の変異で落ちることを確認する。follow-up で可。

### n1（nit）: autoTitleDeleted は Excel VM での確認項目に回す
- 根拠: タイトルの無いグラフで `c:autoTitleDeleted` を省略すると、系列が 1 つなら Excel が系列名をタイトルとして自動で出すことがある。PR の manual-check ケースはどれもタイトル付きで、この挙動は確かめられない。
- 修正案: VM での確認時に、タイトルなし・系列 1 つのグラフを 1 ケース足して見る（この PR の必須事項ではない）。

## 他の PR との干渉
PR #279（P5e-3 キャッシュ更新）は `template.rs`、`tests/charts.rs`、`manual_check.rs`、ADR-0017、`expected.json` を共有する。`git merge-tree` で #277 の head と #279 の head を合わせると衝突は出ない。#279 の `refresh.rs` は `c:f`、キャッシュ、`ptCount` を名前で探すので、marker と spPr の順序や新しい要素の影響は受けない。後からマージする側は `expected.json` の 44・48・51 の行を目で確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
