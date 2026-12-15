# PR #509 レビュー（Opus, round 2）

対象: impl/0023-u4b1-range-writes @ 2a489c0929d1781666a83c1a084c896d482246d7

## 結論（先に）
round 1 の 4 件はプローブと変異で直っていることを確かめた（数値は値で比べ、array/spill の往復は `Ok(0)`・バイト同一。
ふりがな・リッチ・重複項目の文字列も `Ok(0)`。clearing set の 3 条件はそれぞれテストで守られている）。
ただし文字列の事前 drop が「`read_range` と同じ解決」ではなく `item_text` を `escape::decode` した値で比べているため、
`read_range` が別の文字列を返すセルで、書き込みが黙って drop される（`Ok(0)` なのに読み返すと書いた値でない）。converged: no。

## 前ラウンドの解消状況
- M1: 解消。`0.33333333333333331`・`2E-3` の array メンバーを含む往復は値・数式モードとも `Ok(0)`・バイト同一。
  数値の腕を無効にする変異で `excel_spelled_numbers_…` と `a_date_cell_with_an_unusual_serial_…` が落ちる。
- M2: 解消（ただし下の M1 を参照）。数値でない平文比較になり、ふりがな・リッチ・重複項目で `Ok(0)`。文字列の腕を無効にする変異で 2 テストが落ちる。
- m1: 解消。`covered_shared_groups` の 3 条件を外す変異で新しい 3 テストが落ちる。
- m2: 解消。ADR-0023 の U4b-1 note に記載、テストあり。

## Findings

### M1（Major）: 文字列の事前 drop が `read_range` の読み方と違う平文で比べ、読み返すと書いた値にならない書き込みを `Ok(0)` で drop する
- 根拠: `reads_equal`（`crates/ooxml-xlsx/src/worksheet.rs` の新しい `State::Str` の腕）は `escape::decode(text)` と比べる。
  `text` は `journal/state.rs` の `item_text`（`t` を生のまま連結）で、`read_range` が使う `text_of`
  （`xml:space="preserve"` の無い `t` の外側の空白を落とし、`_xHHHH_` を `t` ごとに復号）と解決が違う。
  タスク仕様は「`read_range` の値と同じ解決」で比べるとしている。プローブ:
  - `<c t='inlineStr'><is><t> a </t></is></c>`（preserve なし。`read_range` は `"a"`）に `String(" a ")` → `Ok(0)`・バイト同一。
    読み返すと `"a"` のまま（書いた値が反映されないのに成功を返す）。
  - 同じセルの値モードの往復（`String("a")`）→ `Ok(1)` で `<t>a</t>` に書き換わる（oracle 3 の「全部同じ値なら `Ok(0)`」に反する）。
  - `<is><r><t>_x00</t></r><r><t>41_</t></r></is>`（`read_range` は `"_x0041_"`）に `String("A")` → `Ok(0)`。読み返すと `"_x0041_"`。
  共有文字列の項目も `shared_text` → `item_text` で同じ経路を通る。
- 修正案: 事前 drop の文字列は `text_of`（`read_range` と同じ関数・同じ入力）で解決した平文と比べる。
  preserve の無い外側空白と、run をまたぐ `_xHHHH_` のそれぞれで「違う値は適用・同じ値は `Ok(0)`」のテストを足す。

### n1（nit）: `-0` と `0` は値で等しいので互いに drop される
- 根拠: `<v>-0</v>` に `Number(0.0)`、`<v>0</v>` に `Number(-0.0)` はどちらも `Ok(0)`（`read_range` は `-0.0` / `0.0` のまま）。
  f64 の `==` では等しく Excel の表示も同じなので挙動は妥当。U4b-1 note に「値の比較は f64 の `==`（`-0 == 0`、NaN は drop しない）」と 1 文あるとよい。

## 確認したこと（問題なし）
- 読めない `v`（`abc`）、`NaN` の格納値は drop しない。`INF`/`NaN` の書き込みは drop 前に `InvalidNumber` で拒否、バイト同一。
- `t="e"`・`t="b"`・`t="str"`（数式なし）・数値の見た目の文字列セルへの `Number(1.0)`、数値セルへの `String("1")`/`Bool(true)` はすべて適用（`Ok(1)`）。
- `_x0041_` の 1 つの `t`、`a&amp;b` は平文どおりに drop され、`String("_x0041_")` は `_x005F_x0041_` で適用される。
- drop される文字列＋新しい文字列＋array メンバーへの書き込みの呼び出しは `ArrayResultCell`、バイト同一。
  inline 文字列だけの本で文字列の往復は `Ok(0)`、sst を作らずバイト同一。
- R1: `content_style_same` は変わっておらず、新しい分岐は 0023 の `reads_equal` だけにある（呼び出し元は `write_changed_cells_inner` のみ）。
- `cargo test -p ooxml-xlsx --test range_writes`: 45 passed。
- 他の open PR: #491（`worksheet.rs`・`journal/state.rs`）、#276（`edit.rs`）は round 1 と同じく関数の重なりなし。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 1）
