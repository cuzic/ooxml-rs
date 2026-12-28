# PR #749 レビュー（Opus, round 1）

対象: fix/xlsx-empty-formula-value @ 08e9d1b86d2f304cfdfda55f9b90ed1385c3f988

## 結論（先に）
読み取りの意味だけを変える修正で、書き込み経路には触れていない（`<v/>` を書き換える・落とす経路は増えていない）。
`CellRef::value()` の呼び出し元（read_range / scalar / Journal の normalized 読み・extent / tables のヘッダー名・
ヘッダー書き込み・シフト / table_rename / charts の系列キャッシュ）を追い、Empty になって悪化する経路は見つからなかった。
converged: yes（Blocker/Major 0）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 局所性: 差分は `value()` と `has_extent_content()` の読み取りだけ。編集の等価判定（worksheet.rs の `<v>` 生テキスト比較、
  edit.rs / cell_state.rs）は `value()` を使わず変化なし。`table_cell_has_content` は `<v>` の有無で判定するので、
  `<c><v/></c>` への表の作成は従来どおり「cell not empty」で拒否（安全側）。
- tables のヘッダー: 数式なし `<c><v/></c>` は既定名 `ColumnN`（以前は Err）。数式あり `<f>..<v/>` は従来どおり `HeaderNotText`。
- tables のシフト（tables.rs:1325）: `<f>..<v/>` は以前 Err で拒否、今は数式つき Empty として移動。空キャッシュが消えるだけで値は失わない。
- `t="s"` 空は引き続き Err、`t="str"` 空は `String("")`、`t="inlineStr"` は先に分岐していて無関係。
  `t="e"` / `t="d"` の空は `Error("")` / `Date("")` から Empty に変わる（read_range の `stored_error` 判定は型属性で行うので
  scalar は従来どおり `allow_error` なしで None）。
- Journal: `read_range` / `used_range` / `first_free_row` は shadow の Worksheet を通るので同じ判定。
- openpyxl は `data_only=True` で `<v></v>` を None と読むので、Empty とする解釈と一致する。
- 変異: `value()` のフィルタを外すと `cell_value_reads_empty_v_as_empty` が落ち、`empty_v_is_text` から String / SharedString を
  外すとそれぞれ F2 の assert・`empty_shared_string_index_still_errors` が落ちる（コードから確認）。

## Findings
### m1（Minor, 既存）: ExcelJS 互換のストリーミング読み取りは同じ openpyxl ファイルの数式を 0 と読む
- 根拠: `packages/xlsx/src/exceljs-stream-reader-node.js` の `readValue` は `WorksheetRows` の生テキスト `""` を受け、
  既定の型で `Number("")` = 0、`t="b"` で false、`t="d"` で `dateFromIso("")` を返す。`read_range` は今回 Empty（null）。
  PR 本文の「streaming readers return raw text … no change there」は Rust 側では正しいが、JS 側の解釈で値がずれる。差分外の既存挙動。
- 修正案: follow-up で `readValue` を `text === undefined || (text === '' && kind !== 'str' && kind !== 's')` なら null にし、openpyxl 由来の fixture で突き合わせる。

### m2（Minor）: `used_range_accepts_empty_v` が結果を確かめていない
- 根拠: `.unwrap()` だけなので、`has_extent_content` で空 `<v/>` を内容ありとする変異（数式なしで `Ok(true)`）が生き残る。
- 修正案: 数式なし `<c r="H2"><v/></c>` のような列外のセルを置き、`UsedRange::Values` の範囲と `first_free_row(Some(7), Values)` を assert する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
