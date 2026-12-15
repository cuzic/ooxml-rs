# PR #509 レビュー（Opus, round 4）

対象: impl/0023-u4b1-range-writes @ 75065158e14571cd5f1df3150b3cfb10205564c8

## 結論（先に）
round 3 の M1・m1 は直っている。`read_string` は `CellRef::value` と同じ `data_type()`・同じ解読を使っており、
数式キャッシュの `t="str"`・`t="s"`・`inlineStr`、空白入りの `t`、ぶら下がり index でプローブが `read_range` と一致した。
ただし監査の表の「定数の `t="str"` も読みで比べる」は実装されていない。`t="str"` の非数式セル（`State::Value`）は
`State::Str` の腕に入らず `content_style_same` で必ず不一致になり、Excel が配列数式の結果セルに書く `t="str"` を含む範囲の
値モード往復が `ArrayResultCell` で丸ごと拒否される。converged: no。

## 前ラウンドの解消状況
- M1: 解消。`<f>"a"&amp;CHAR(13)</f>` に `<v>a_x000D_</v>`・`a_x000d_`・`_x0041_` の値モード往復が `Ok(0)`・バイト同一で数式が残る。
  違う文字列は `Ok(1)`。`read_string` の `String` の腕を `value()`（未解読）に戻す変異で
  `a_str_formula_cache_with_escapes_round_trips_for_free_and_a_different_string_applies` が落ちる。
- m1: 解消。`with_sst` の preserve なし外側空白・run をまたぐ `_xHHHH_` のテストが入った（round 3 で落ちることを確かめた入力と同じ）。

## Findings

### M1（Major）: `t="str"` の非数式セルを文字列として比べず、配列数式の文字列結果を含む範囲の往復が拒否される
- 根拠: `reads_equal` の非数式の腕（`crates/ooxml-xlsx/src/worksheet.rs`）は `State::Str { .. }` だけを `read_string` で比べる。
  `journal/state.rs` の分類で `State::Str` になるのは `t="s"`（解決できる index）と `t="inlineStr"` だけで、
  `t="str"` の定数は `State::Value { t: "str", v }` になり `content_style_same` に落ちて必ず不一致になる。
  Excel は配列数式（CSE・動的配列のスピル）の結果セルの文字列を `t="str"` で書くので、プローブ:
  - `<c r='A1' t='str'><f t='array' ref='A1:A2'>{"a";"b"}</f><v>a</v></c>` ＋ `<c r='A2' t='str'><v>b</v></c>` を
    `read_range(A1:A2)` で読み（`Text("a")` `Text("b")`）、そのまま書き戻す → 値モード・数式モードとも
    `Err(ArrayResultCell { cell: "A2", anchor: "A1" })`（バイトは同一）。同じ形の `t="b"`・`t="e"` の結果セルは `Ok(0)`。
  - 配列の外の `t="str"` 定数（`<c t='str'><v>a</v></c>`）も往復が `Ok(2)` になり inline 文字列に書き換わる（文字は保たれる）。
  round 1 M1 の「配列・スピル領域の往復は無料」（数値だけテストされている）と §6.2 の「読んで変えずに書き戻した値は drop」に反し、
  文字列を返す配列数式を含む範囲では値モードの往復が使えない。PR 本文の監査表の
  「constant `t="str"` | `escape::decode(v)` | now also compared by read」は実装と食い違っている。
- 修正案: 非数式の腕の文字列比較を `State::Str` に限らず（`State::Value` も含めて）`read_string` で行う
  （`read_string` は文字列型でなければ `None` を返すので他の型には効かない）。`t="str"` の配列結果セル
  （`_x000D_` を含むものも）を持つ範囲の値・数式モード往復が `Ok(0)`・バイト同一になるテストと、
  違う文字列を結果セルに書くと従来どおり `ArrayResultCell` になるテストを足す。監査表の該当行を直す。

### m1（Minor）: `t="d"` の数式キャッシュは値モードの往復で数式を失う（監査表に行が無い）
- 根拠: `<c t="d"><f>DATE(2020,1,1)</f><v>2020-01-01T00:00:00</v></c>`（スタイル付きのブック）を `read_range` は
  `DateTime(2020-01-01)`・`date_kind: None` で返す。書き戻せる値は `DateTime(d, kind)` だけで、どの `kind` でも
  `style` が変わる扱いになり適用され、結果は `<c r="A1" s="1"><v>43831</v></c>`（数式が消える）。
  Excel は `t="d"` を書かないので実際のファイルでは稀だが、監査表は定数の日付しか扱っておらず、数式キャッシュの日付の行が無い。
- 修正案: 数式キャッシュの `t="d"` を `read_iso_date` と同じ解読で比べて drop するか、drop しないことを ADR の note に限界として書く。

## 確認したこと（問題なし）
- `read_string` と `read_range` の一致（数式キャッシュ）:
  - `t="s"`: index 0/1/2（`x`、preserve なし `" a "`、run をまたぐ `_x00`+`41_`）は読んだ値（`"x"` `"a"` `"_x0041_"`）で `Ok(0)`・バイト同一、
    それ以外（`"A"` `" a "` 等）は `Ok(1)` で数式が値に置き換わる。`<v> 0</v>` は両者とも `"x"` と読む。
    ぶら下がり index（9）は `read_range` が `Err`、書き込みは適用（drop しない）。
  - `inlineStr`: `<is>` の平文・preserve なし外側空白・run をまたぐ escape は一致。`<is>` が無く `<v>` だけのものは
    `read_range` が `Blank`、`read_string` が `None` で、文字列の書き込みは適用される。
  - `t` の空白（`' str'` `'str '`）: `data_type()` は両者で同じに解決し（`read_range` も `Text("x")`）、同じ値は drop、違う値は適用。
    `t=' s'` は `read_range` が `Err`、書き込みは適用。`t='STR'`・`t` 無し・`n`/`e`/`b`/`d` に文字列を書くと適用（`read_string` は `None`）。
  - 数値・bool・error の数式キャッシュは `known(..)` で型を見るようになり、`trim` を外しても `read_range` と同じ解決。
- 保留中の strip: Workbook 側は strip を即時に行う。前のセルを書いた後の別呼び出しでは依存セルの `<v>`・`<is>`・`t` が消えて
  `read_range` が `Blank` を返し、古い値の書き戻しは適用される（数値・`str`・`inlineStr` の 3 形で確認）。
  同じ呼び出しで前のセルと依存セル（キャッシュと同じ値）を書くと依存セルは呼び出し前の状態で drop され、数式が残ってキャッシュだけ strip される。
  これは §6.2 の「呼び出し前の状態で判定する」規則どおりで、Journal 版と一致する。
- `Err ⇒ byte-identical`: 上の `ArrayResultCell`・`NoStylesPart`・`InvalidArgument` はいずれもバイト同一。この差分は検証の順序を変えていない。
- R1: `edit.rs` は round 3 の head から無変更。このラウンドの差分は `worksheet.rs` の `reads_equal`/`read_string` とテストだけ。
- `cargo test -p ooxml-xlsx --test range_writes`: 49 passed。
- 他の open PR: #491・#276 が `worksheet.rs` か `edit.rs` に触るが、`reads_equal`・`read_string`・`content_style_same` の本体とは重ならない（#276 は `strip_cells` の引数追加）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
