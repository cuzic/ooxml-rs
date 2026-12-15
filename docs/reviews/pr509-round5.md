# PR #509 レビュー（Opus, round 5）

対象: impl/0023-u4b1-range-writes @ fafa288ef759b3f6bcca635f5ccba6e6ee488fe1

## 結論（先に）
round 4 の M1・m1 は直っている。`t="str"` の非数式セル（`State::Value { t: "str" }`）も `read_string` で比べるようになり、
文字列を返す配列数式の結果範囲の往復が値モード・数式モードとも `Ok(0)`・バイト同一になった。違う文字列は従来どおり
`ArrayResultCell` で拒否され、バイトも同一。新しい腕が書き込みを誤って落とす（データを失う）入力は見つからなかった。
Excel が書かない綴り（`t` に空白・bool の `<v>` に空白）の配列結果セルで安全側に拒否する Minor が 1 件残るだけ。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`<f t='array' ref='A1:A3'>` の結果セル `t='str'`（`a_x000D_`・`b`・`c_x000d_`）を `read_range` で読んで書き戻すと
  値モード・数式モードとも `Ok(0)`・バイト同一。A2 に `"z"`、A3 に未解読の `"c_x000d_"`、A2 に数値を書くと `ArrayResultCell`・バイト同一。
  A3 に読んだ値 `"c\r"` を書くと `Ok(0)`（変えていないので drop が正しい）。テスト
  `a_constant_str_array_result_cell_round_trips_for_free_and_a_different_string_refuses` が同じ形を固定している。
- m1: 解消（文書化）。ADR の note に `t="d"` の数式キャッシュは値モード往復で数式を失う既知の挙動として書かれた。Excel は `t="d"` を書かないので限界として妥当。

## Findings

### m1（Minor）: Excel が書かない綴りの配列結果セルは、変えずに書き戻しても拒否される
- 根拠: 非数式の腕の比較は `State::Value` の `t` を生の属性値で照合する（`t == "str"`・`t == "n"`）。
  `<c r='A2' t=' str'><v>b</v></c>` を結果セルに持つ配列範囲は、`read_range` が `Text("b")` と読むのに、
  書き戻しは `content_style_same` に落ちて不一致になり `Err(ArrayResultCell)`（バイト同一）。
  bool の結果セル `<c t='b'><v> 1</v></c>` も同様（`Bool(true)` と読むが literal 比較で不一致）。
  拒否はバイト同一で、配列外のセルなら書き込みが適用されて値は保たれるので、データは失われない。Excel の出力には現れない。
- 修正案: follow-up で、非数式の bool・error・数値も `t` を `data_type()` で解決して読みの形で比べるか、ADR の note に限界として書く。

## 確認したこと（問題なし）
- 配列外の `t="str"` 定数（§6.2 の「読みとして同じ」）: `<v> a_x0041_ </v>` は `Text(" aA ")` と読み、同じ値の書き戻しは `Ok(0)` で
  `t='str'` の保存形のまま残る。保存形（`str` か inline か shared か）は読みに現れないので、drop で失われる情報は無い。
  違う値は `Ok(1)` で inline 文字列になる。`<v></v>` は `Text("")` と読み `""` の書き戻しは drop、`<v>` の無い `t='str'` は
  `Blank` と読み `""` の書き込みは適用（inline の空文字列）。`t='str' s='0'` の `<v>1</v>` は `Text("1")`：`"1"` は drop、
  `Number(1)` は適用されて数値になる（型が変わる書き込みを落とさない）。
- 新しい腕は文字列の書き込み（`Shared`/`Text` の op と `CellWrite::String`）かつ `t == "str"` に限られ、`read_string` は
  `data_type()` が `String` 以外なら `None` を返すので、他の型・他の op には効かない。`style` は文字列書き込みでは常に `None`。
- ガードとの関係: drop は従来どおりガードの前で、変えていないセルだけを外す。違う値は `ArrayResultCell` に届く。
  `cm='1'` の anchor（metadata part なし）は `UnknownCellMetadata` で拒否・バイト同一で、この差分とは無関係。
  数値と文字列が混じる配列（`{1;"b"}`）は `Ok(0)`。
- `reads_equal` 全体: 非数式の数値は f64、`t="s"`/`inlineStr`/`t="str"` の文字列は `read_string`（`read_range` と同じ解読）、
  それ以外（bool・error・Clear など）は `content_style_same` の literal 比較。literal が一致するなら読みも一致するので、
  この経路で誤って落とすことはない（読みが同じで literal が違う場合は上の m1 の安全側）。数式セルは型を `known(..)` で確かめてから比べる。
  読みと違う形で比べて誤って drop する腕は見つからなかった。
- R1: `edit.rs`・`journal/` は round 4 の head（75065158）から無変更。この差分は `worksheet.rs` の 1 腕・テスト 1 本・ADR note だけ。
- `cargo test -p ooxml-xlsx --test range_writes`: 50 passed（プローブを除く）。
- 他の open PR: #491・#276 が `worksheet.rs` か `edit.rs` に触るが、`reads_equal`・`read_string` とは重ならない（round 4 と同じ）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
