# Table・TableRow・TableCell（ADR-0038 M1 unit 7）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- 表だけの新しい本文では、G3 の配置の基準になる段落が無いため、表の前に空段落が残る。これは既知の差として
  known-differences と ADR に理由つきで記録し、Rust の API は足さない（owner 決定 2026-12-31。Word も表の隣に段落を置く）。
- upstream `src/file/table/` の M1 契約: width（`WidthType` の dxa/pct/auto/nil）、columnWidths、layout、borders、
  margins、alignment、indent、rows（height と `HeightRule`、tableHeader、cantSplit）、cells（width、columnSpan、rowSpan →
  vMerge の展開、shading、verticalAlign、margins、borders、children）。セルの中の表（入れ子）も。
- rowSpan は upstream と同じく後続行に `vMerge continue` のセルを差し込む（`src/file/table/table.ts` の行を引く）。
- 表で終わるセル・コンテナの末尾の空段落は G3 の規則（#775 の決定）のまま。
- Rust 側は G3 の `insert_table` と `TableSpec`。セル内の段落・run は du1/du4 と同じ経路。

## 受け入れ条件
- 結合（横・縦・両方）、入れ子、各幅の種類の単体テストと e2e（python-docx の grid・span・セル文字列）。
