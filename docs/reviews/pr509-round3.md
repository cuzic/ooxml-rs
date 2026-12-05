# PR #509 レビュー（Opus, round 3）

対象: impl/0023-u4b1-range-writes @ 707098e5dc07a07eb1eb69b5113233f321cb26c8

## 結論（先に）
round 2 の M1 は直っている。数式の無い文字列セルの事前 drop は `read_range` と同じ関数・同じ入力
（inline は `text_of`、共有は `wb.shared_strings` の解決済みキャッシュ）で比べるようになり、
共有項目・inline の各形（平文・リッチ・ふりがな・preserve なしの外側空白・run をまたぐ `_xHHHH_`・
ぶら下がり index・同じセッションで追加した項目）でプローブが `read_range` と一致した。
ただし同じ「`read_range` と違う読み方で比べる」問題が `t="str"` の数式キャッシュの腕に残っており、
`_x000D_` を含むキャッシュの値モード往復で数式が定数に置き換わる（`Ok(1)`）。converged: no。

## 前ラウンドの解消状況
- M1: 解消。`<t> a </t>`（preserve なし）に `String(" a ")` → `Ok(1)`、読み返し・再オープン後も `" a "`。
  読んだ値 `"a"` の書き戻し → `Ok(0)`・バイト同一。`_x00`+`41_` の run に `String("A")` → `Ok(1)`、
  `String("_x0041_")`（読んだ値）→ `Ok(0)`。比較を `escape::decode(item_text)` に戻す変異で新しい 2 テストが落ちる。
- n1: 解消。ADR-0023 の U4b-1 note に f64 の `==`（`-0`/`0`、NaN）と `text_of` の 1 文がある。

## Findings

### M1（Major）: `t="str"` の数式キャッシュを `read_range` と違う形で比べ、値モードの往復で数式を定数に置き換える
- 根拠: `reads_equal` の数式セルの腕（`crates/ooxml-xlsx/src/worksheet.rs`、
  `(CellOp::Text(_) | CellOp::Shared(_), Some(cache))`）は `*cache == escape::encode(s)` で比べる。
  `read_range` は `t="str"` を `escape::decode(v)`（`CellRef::value` の `CellValues::String` の腕）で読む。
  `encode` は `\t` `\n` `\r` を escape しない・hex を大文字で書く・正規形しか作らないので、`decode(cache) == s` でも
  `cache != encode(s)` になる。プローブ（値モード、`writes_of(read, false)` をそのまま書き戻す）:
  - `<c t='str'><f>"a"&amp;CHAR(13)</f><v>a_x000D_</v></c>`（Excel は CR を `_x000D_` で書く）→ `read_range` は `"a\r"`、
    書き戻しは `Ok(1)`。保存後のセルは `<c r="A1" t="inlineStr"><is><t xml:space="preserve">a&#13;</t></is></c>` で、**数式が消える**。
  - `<v>a_x000d_</v>`（小文字）、`<v>_x0041_</v>`（`"A"` と読む）も同じく `Ok(1)`。
  §6.2 の「読んで変えずに書き戻した値は drop」と oracle 3（数式の保存）に反し、`Ok` で黙って数式を失う。
  round 2 の M1 と同じ種類（`read_range` と同じ解決で比べていない）で、この腕は round 1 から変わっていない。
- 修正案: `t == Some("str") && escape::decode(cache) == *s` で比べる（`read_range` と同じ解決）。
  `_x000D_`・小文字 hex・`_x0041_` のキャッシュで値モード往復が `Ok(0)`・バイト同一になるテストと、
  違う文字列は適用されるテストを足す。

### m1（Minor）: 共有文字列の腕を `read_range` の解決に替えたことを守るテストが無い
- 根拠: 新しい 2 テストはどちらも inline 文字列。共有の腕だけを `escape::decode(item_text)` に戻す変異で、
  コミット済みの `range_writes` は全部通る（手元のプローブ `<si><t> a </t></si>`・`<si><r><t>_x00</t></r><r><t>41_</t></r></si>`
  ・`<si><t>x_x000D_y</t></si>` だけが落ちる）。
- 修正案: `with_sst` で preserve なしの外側空白と run をまたぐ `_xHHHH_` の項目を作り、同じ値 `Ok(0)`・違う値 `Ok(1)` を確かめるテストを足す。

## 確認したこと（問題なし）
- 共有項目: 平文・リッチ run・`rPh`+`phoneticPr`・preserve 付き外側空白・`_x000D_` を含む項目の往復は値・数式モードとも `Ok(0)`・バイト同一。
  違う値（`" a "` `"A"` `"b"` `"c"` `"漢かん"` `"x_x000D_y"`）は `Ok(1)` で、再オープン後に書いた値で読める。
- inline: `rPh` 付き、preserve あり/なしの run 混在（`" p q"` と読む）、小文字 `_x000a_` も同じく一致。
- ぶら下がり index（範囲外、ちょうど次の slot）は `Str` にならず `content_style_same` の腕で適用され、再オープン後 `"new"`。
- 同じセッションで追加した項目（`" new "`）に同じ値 → `Ok(0)`、`"new"` → `Ok(1)`、別セルへの `" new "` も読み返しが一致。
  `wb.shared_strings` は open 時に読み込まれ、registry の apply・truncate・compaction・restore で追従している（読む側と同じキャッシュなので一致は構成上も成り立つ）。
- `Err ⇒ byte-identical`: drop される文字列と `Number(NaN)` を同じ呼び出しに入れると `InvalidNumber`、バイト同一（検証は drop の前）。
- R1: このラウンドの差分は `reads_equal` の文字列の腕だけで、`edit.rs` は round 2 から無変更。`content_style_same` は origin/main からの引数の付け替えのみ。
- `cargo test -p ooxml-xlsx --test range_writes`: 47 passed。
- 他の open PR: #491 は `worksheet.rs` の `CellRef`（239 行付近）と `journal/state.rs` に触るが、`reads_equal` とは重ならない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
