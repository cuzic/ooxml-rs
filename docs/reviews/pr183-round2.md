# PR #183 レビュー（Opus, round 2）

対象: impl/xlsx-ej-c4b @ 8f0a67b5401ebd4805858f8c3b30fbcea917ebf7

## 結論（先に）
B1 は直った。項目の番号を子の位置に引き直す `ReorderPlan` と、変更前にすべての計画を立てる二段構えは正しく働く。
空白とコメントが全項目の間にある Base でも、Base の項目の番号とバイトは保たれる。m1 も直った。
ただし新たに 2 件の Major がある。
M1: Base に `cellXfs` が無いとき、予約の `xf` 0・font 0・fills 0/1・border 0 が明示的に参照されていると、先頭に固定されない。
`s` のないセルの見た目が `Ok` のまま変わる。
M2: 空白で終わるテーブルでは、survivor を置く位置が履歴によって変わり、oracle 11 のバイト一致が破れる。
converged: **no**

## 前ラウンドの解消状況
- B1（Blocker）: **解消**。round 1 のプローブ 1〜3 は、それぞれ `b1_indented_reorder`、`b1_poi_reorder`、`b1_indented_xf_rewrite_with_dxf`（および poi 版）として通る。
  さらに次の Base でも、Base の項目と `s` の解決は正しかった。
  - 全テーブル（`numFmts` fonts fills borders `cellXfs`）で、すべての項目の前後にコメントと空白があり、末尾にも空白がある Base。
    Base の custom `numFmt` は 170 と 171。
  - そこにノイズ（`numFmt` と strike の書き戻し）と、後ろから先に書く順の bold・italic・`numFmt` を加えた。
  - 変異で `insert_at` を旧来の `base_count` に戻すと、`b1_*` の 6 テストが落ちる。
  - `Err` の経路: 照合はすべて最初の変更より前にあり、`err_failed_compact_leaves_tree_unchanged` が通る。
  - `mc:AlternateContent` や未知の要素を含むテーブルは、`Table::read` で `has_ac`、または `!stable` になる。
    そのため `main` は追記を拒否し、コンパクト化もそのテーブルを飛ばす（コードで確認）。
- m1（Minor）: **解消**。同じコードの dxf の id は共有する。dxf を先に作った場合（セルは書き込み時に 165、コンパクト後に 164）も、後に作った場合（164）も、セル側の結果は 164 で一致する。
  survivor が 2 つで、dxf のコードが交差する場合（X と Y、dxf は Y=164、X=165）も、ぶら下がりや重複は無い（X=165、Y=166）。

## Findings

### M1（Major）: Base に `cellXfs` が無いと、明示的に参照された予約項目（`xf` 0・font 0・fills 0/1・border 0）が先頭に固定されず、`s` のないセルの見た目が変わる
- 根拠: `styles.rs` `compact_styles_inner` の
  `if base.cell_xfs == 0 && !order.is_empty() && cur_xfs > 0 && seen.insert(0) { order.insert(0, 0); }`。
  `xf` 0 がすでに `order` にあると（あるセルが `s="0"` を持ち、それより前に別の session の `xf` が出る場合）、
  `insert` は `false` を返し、0 は先頭に移らない。font と border の固定（`font_seen.insert(0)`）も同じ形である。
  fills の固定は、未出のときだけ位置を探して挿入する。そのため、0 がすでに後ろにあると 0/1 の位置が崩れる。
  プローブ（コミットしない）:
  1. Base は `<styleSheet xmlns=…/>`（中身のない stylesheet）。
  2. `A1` を bold と赤の塗りにし、`B1` に `set_style_index(0)`、`C1` に `set_number(1.0)`（`s` なし）を書く。
  3. `compact_styles` は `Ok` を返す。

  出力は次のとおり。
  - `cellXfs` は `[bold+fill の xf, 既定 xf]`。
  - fonts は `[bold, 既定]`。
  - fills は `[gray125, 赤, none]`。
  - `C1`（`s` なし ⇒ `xf` 0）は bold に赤の塗りで表示される。
  - fill 0 が gray125 に、fill 1 が赤になる。Excel は fills 0/1 を予約として扱うため、赤は失われる。

  空白は関係しない。round 1 の head にもあった。T9 は `xf` 0 が暗黙参照だけの場合しか見ていない。
- 修正案: 予約項目は、参照の有無や順序にかかわらず先頭に固定する。たとえば `order.retain(|&x| x != 0)` のあとで 0 を先頭に入れる。font 0・border 0・fills 0/1 も同様にする。
  そのうえで「Base に styles が無い、または空。ある session の `xf` の後ろに `s="0"` のセルがある」テストを足す。

### M2（Major）: 末尾に空白やコメントがあるテーブルでは、survivor の位置が履歴で変わる（oracle 11 のバイト一致違反）
- 根拠: `main` の追記（`append_to` → `get_or_insert` + build）は、テーブルの子の末尾、つまり末尾の空白の後ろに置く。
  並べ替えが不要な履歴（`canonical`）では、その位置のまま残る。
  一方、並べ替えが走る履歴では `insert_at = items[base_count-1] + 1`、つまり最後の Base 項目の直後に置かれ、末尾の空白より前になる。
  ADR-0024 の oracle 11 は「epoch 内ではバイト一致」と定めている。
  プローブ: Base は `Workbook::new()` の `styles.xml` に `><` → `>\n  <` を施したもの。
  - F: `A1` を bold にして compact。
  - L: `A1` を italic → `set_style_index(0)` → bold にして compact。

  `styles.xml` の差は次のとおり。
  - F: `<xf … applyFont="1"/></cellXfs>`（survivor が空白の後ろ）。
  - L: `…xfId="0"/><xf … applyFont="1"/>\n  </cellXfs>`（survivor が空白の前）。

  `fonts` も同じである。Base の `<cellXfs count="0">` に空白やコメントがある場合も、`insert_at = 0` で同じ差になる。
  意味は等価で、壊れたファイルにはならない。ただし、R4 の目的である履歴独立性の規則違反になる。
  インデントされた Base（poi の fixture や、テストの `indented()`）ではいつでも起きる。
- 修正案: survivor の挿入位置を `main` の追記と同じにする（`items[base_count..]` を除いたあと、テーブルの子の末尾に置く）。
  あるいは、`canonical` の場合も同じ位置に正規化する。そのうえで、インデントされた Base での F/L バイト一致テストを足す。

## 確認したこと（問題なし）
- 二段構え（計画 → 実行）。`numFmt` の振り直しと `xf` の id 書き換えは、毎回新しく作る項目表から子の位置を引く。
- 数値の割り当ては、Base の custom id（170 と 171）を避け、`first_session_numfmt` から振る。コードの違う dxf の id は飛ばし、同じコードの dxf の id は共有する。
  survivor 同士で id が重複することは無い。
- Base のテーブルが空で、空白を含み、`@count="0"` を持つ場合。survivor が無くなった `numFmts` は Base の形のまま残る（`count="0"`）。
- ほかの open PR: #182 が ADR-0024 に触れる（前ラウンドと同じ。衝突は注記の位置程度）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 0 / nit 0）
