# PR #193 レビュー（Opus, round 1）

対象: impl/xlsx-phase5e1-charts @ 4d55a43e55df59b8cd725e5fe836e0b7f7fd5edf

## 結論（先に）
骨格（1 操作 1 plan、`<drawing>` の挿入は新規 drawing のときだけ、StalePlan で無毒化、
既存 drawing への追記の局所性、chart part の採番、shape id、sheet 名の引用、日付と 1904）は
プローブでも正しかった。ただし `Ok` で Excel が開けない chart part を書く入力が 2 系統ある:
セルの文字列に XML で運べない文字（`_x0001_` で保存された制御文字など）があると、それを
`c:v` に生で書く（M1）。line/scatter 以外の系列に marker を指定すると、スキーマに無い
`c:marker` を `c:ser` に書く（M2）。converged: no（Major 2）。

## 前ラウンドの解消状況
初回のため無し。

## Findings

### M1（Major）: セル値由来の `c:v` を ST_Xstring で符号化せず、制御文字をそのまま書いて XML として壊れた chart part を作る
- 根拠: `crates/ooxml-xlsx/src/charts/template.rs:103`（`str_cache`）と `:163` / `:199`（リテラルの系列名）は
  `esc`（`:47`、`partial_escape` で `<>&` だけ）で書く。`source.rs:173` の `str_point` は
  `CellValue::String` を復号済みのまま渡す。プローブ: `sharedStrings.xml` に `a_x0001_b`
  （正当な Excel のファイルにある形。`write_string("a\u{1}b")` でも同じ sst になる）を持つセルを
  カテゴリに指定すると、`insert_chart` は `Ok(2)` で、`xl/charts/chart1.xml` に生の `0x01` が入る。
  XML 1.0 では不正な文字なので、Excel・LibreOffice の XML パーサーは chart part を読めない
  （`XmlDocument::parse` は文字を検査しないので、PR のテストでは見つからない）。タイトルと系列名は
  `clean_text` で拒否しているが、キャッシュの値は検査も符号化もしていない。
  あわせて `c:v` は ST_Xstring なので、セルの値や系列名がそのまま `_x0041_` だと Excel は `A` と読む
  （プローブ: `.name("_x0042_")` → `<c:tx><c:v>_x0042_</c:v></c:tx>`。Excel では系列名が `B` になる。
  `Ok` で黙って値が変わる）。ADR-0017 Test oracles 6 は ST_Xstring 符号器の変異検査を求めている。
- 修正案: `c:v`（strCache の点、リテラルの `tx/v`）を既存の `crate::escape::encode`（`images/drawing.rs:92` の
  `write_xstring_attribute` が使っているもの）で `_xHHHH_` / `_x005F_` 符号化してからエスケープする。
  制御文字のセルと `_x0041_` のセル・系列名の往復テスト、符号化を外す変異が落ちることを確かめる
  （`a:t` は xsd:string なので、タイトルは現状の拒否のままでよい）。

### M2（Major）: bar / column / pie / area の系列に marker を指定すると、スキーマに無い `c:marker` を書く
- 根拠: `Series::marker` はどの `ChartType` でも受け付け、`template.rs:166` の `push_series` は
  `c:marker` を全種類で書く。ECMA-376 の `CT_BarSer` / `CT_PieSer` / `CT_AreaSer`
  （`reference/ecma-376-transitional-xsd/dml-chart.xsd`）には `marker` 要素が無い（あるのは
  `CT_LineSer` と `CT_ScatterSer` だけ）。プローブ: `ChartType::Column|Pie|Area` で
  `.marker(ChartMarker::Circle)` → `Ok(2)`、`<c:ser><c:idx/><c:order/><c:marker><c:symbol val="circle"/></c:marker><c:cat>…`。
  ooxmlsdk はこの要素を黙って捨てて parse に成功するため `assert_sdk_parses` では検出されない。
  `charts/mod.rs:92` の doc（"Excel ignores it"）には根拠が示されていない。Excel の chart 読み込みは
  スキーマ外の要素で修復ダイアログを出すのが通例で、§7.1 の「RX の要素順のテンプレート、型付きビューで検証」にも
  反する。`markers_match_rx` は Line しか試していない。
- 修正案: line/scatter 以外で `Automatic` 以外の marker を `InvalidChart` で拒否する（Err ⇒ byte-identical のテスト付き）か、
  要素を書かないことにして ADR の note と doc を直す。どちらにしても 4 種類それぞれのテストを付ける。

### m1（Minor）: scatter の系列で `c:marker` が `c:spPr` より前にある（XSD の順序は tx, spPr, marker）
- 根拠: `template.rs:202-204`。rust_xlsxwriter 0.102 の `write_scatter_series` と同じ順（RX と同じ出力）なので、
  Excel が受け付けている可能性は高いが、XSD には合わない。プローブ:
  `<c:marker><c:symbol val="circle"/></c:marker><c:spPr><a:ln w="28575">…`。
- 修正案: XL チェック（Test oracles 7）で marker 付き scatter が修復なしで開くことを確かめ、結果を ADR の note に書く。
  開かなければ順序を XSD に合わせる。

### m2（Minor）: 列全体・行全体の参照で、キャッシュが格子全体になる（巨大な part、遅い）
- 根拠: `source.rs:79-110` は `$A:$A` を 1,048,576 行に広げ、`str_point` は空セルにも `<c:pt><c:v></c:v></c:pt>` を書く。
  プローブ: 3 行しかないシートで `values("Sheet1!$B:$B").categories("Sheet1!$A:$A")` → 10.3 秒、
  chart part 38.7 MB。`$A:$Z` は約 2,700 万点で、`try_reserve` が通るとさらに大きくなる。
  ファイルは壊れないが、実用上の落とし穴になる。
- 修正案: 列全体・行全体はシートの使用範囲（dimension または実在する最後の行・列）で読み、`ptCount` もそこまでにする
  （Excel もそう書く）。少なくとも ADR の note と doc に挙動を書く。

### 確認して問題なかったもの（参考）
- 2 番目の系列での拒否（`NoSuchSheet`、`InvalidFormula`（`XFE1`）、名前の `InvalidChart`）はすべて byte-identical。
- 引用: `It's Q1` → `'It''s Q1'!$B$2:$B$4`、`日本 語`、`A1`、`R1C1`、`TRUE`、`1abc` はすべて引用されて `c:f` に書かれる。
- 既存の chart（rust_xlsxwriter で 2 シートに chart1/chart2）があるファイル: 新しい part は chart3/chart4、
  変わったのは drawing・drawing の rels・CT だけ。drawing1 は元のバイト列の `</xdr:wsDr>` までがそのまま残り、
  anchor が 1 つ追記されただけ。shape id は 3（既存の 2 の次）。
- 日付（`t="d"`、時刻つき）は 1900 系で 45306.520833…、1904 系で 1462 少ない値。インライン文字列、`#N/A`、
  空セルは strCache で正しく、真偽値は numCache で欠損点になる。
- 系列名: `Total!`、`Profit!Loss`、`Wow! Big`、`A1`、`Sheet1` はリテラル、`sheet1!a1` は参照として正規化される。
- 他の open PR: #190 が `bindings/python/src/errors.rs`、#187 が ADR-0017 を触る。どちらも追記同士の衝突だけの見込み。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）
