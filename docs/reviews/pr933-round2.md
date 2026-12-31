# PR #933 レビュー（Opus, round 2）

対象: fix/xlsx-923-drop-emptied-rows-2 @ 23d3fe7c2a0109156dc1de1323d8136a755e78e4

## 結論（先に）
round 1 の M1 は直った。コメント・PI・空白でないテキストを子に持つ行は残り、変異テストでもテストが落ちる。
ただし round 1 で M1 の副作用として挙げた `deleted_uses` の穴は、テキストの子については塞がったが、消える行の **属性値** については開いたままである。この穴を keep オラクルの性質 1 で再現したので M2（Major）とする。修正は 1 行。converged: no。

## 前ラウンドの解消状況
- M1: 解消。`emptied_plain_row` は、子がすべて要素か空白だけのテキストであることを条件にした。`a_row_kept_for_an_attribute_or_child_stays` にコメント・PI・テキストの 3 件が加わった。変異（`Markup` と `Text` を常に `true` にする）を入れると、このテストが落ちることを確認した。
- m1: #934 に分けた。
- n1: 対応不要（round 1 のとおり）。

## Findings

### M2（Major）: 消えた行の属性値がスタイル登録表の判定に入らず、残した登録表がスキャンの結果と食い違う
- 根拠: 新しい分岐は `drop_rows.push(ri)` だけで、行そのものを `deleted_uses` に入れない。`add_removed(row)` も `add_node(row)` も呼ばない。セルは個別に入っている。
  行の削除の経路（`row_number.is_none()`）は `add_removed(doc.source(), row)` を呼ぶ。属性の判定で許すのは名前空間の宣言と `x14ac:dyDescent` で、どちらの値も任意の文字列を取れる。スタイルのスキャン（`text_ids` / `max_attr`）は、`numFmtId='N'` のような文字列を、属性値の中でも読む。
  `ooxml-xlsx-oracles` の `journal::keep` に `kept_equals_scan_and_reopen` を使う一時的なプローブを足し、`custom_book` に対して `delete_cols(0, 1)` を実行した結果:
  - `<row r="2" xmlns:z="urn:numFmtId='900'"><c r="A2"><v>1</v></c></row>` → `"hand-made: the style registry differs from a scan"`
  - `<row r="2" xmlns:x14ac="…/2009/9/ac" x14ac:dyDescent="numFmtId='900'">…</row>` → 同じ
  - `<row r="2"><c r="A2"><v>1</v></c><![CDATA[ ]]>&#32;</row>` → Ok（registry kept）。CDATA や文字参照で書いた空白は、デコード後の値で判定される（`RawText::is_whitespace`）ので行ごと消える。それでもスキャンが読む文字列は作れないので、問題ない。
  ADR-0024 C6f follow-up 4 の性質 1（残した登録表はスキャンと等しい）に反する。性質 2 により、その後の書き込みも再度開いた場合と変わりうる。
- 修正案: 行を消す分岐に `plan.deleted_uses.add_removed(doc.source(), row);` を足す（行の削除の経路と同じ）。この 1 行で上の 2 件が `Ok(false)` になり（登録表を捨てる）、CDATA の件は `Ok(true)` のままであることを手元で確認した。あわせて、keep.rs に「名前空間の宣言か `dyDescent` の値に `numFmtId='…'` を持つ行を `delete_cols` で空にすると、スタイル登録表を捨てる」テストを足す。

## 確認して問題が無かったもの
- CDATA と文字参照: `RawItem::Text` は CDATA も含み、`is_whitespace` はデコード後の値で判定する。中身が空白の CDATA や `&#32;` は消えてよい（要素だけの内容の空白で、意味を持たない）。`<![CDATA[x]]>` と `&#120;` は空白ではないので、行が残る。
- 手元で回したもの: `cargo test -p ooxml-xlsx --all-features --lib -- drop_emptied`（5 件すべて通過）、keep のプローブ、M1 の変異。プローブと変異はコミットしていない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
