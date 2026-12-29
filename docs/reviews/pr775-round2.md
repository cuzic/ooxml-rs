# PR #775 レビュー（Opus, round 2）

対象: loop-dg3a @ 403eeef900c62bd9422f08857a8eb048921d1b6c

## 結論（先に）
M1 は Claude の決定どおり「本文以外の容器で表が最後になるときは、表の直後に空の `<w:p/>` を同じ挿入で書く。本文は足さない」になった。
足した段落で、返す `ParaRef`、後ろの段落の番号、深さ検査、Err ⇒ byte-identical は崩れていない。m1・m2・n1 も挙動で解消を確かめた。
ただ「最後か」の判定が「挿入位置が子の末尾か」なので、セルの最後の子が `w:bookmarkEnd` などの非ブロック要素のとき、段落を足さずにセルの最後のブロック要素が表になる（M1 と同じ形）。
converged: no（Major 1）。

## 前ラウンドの解消状況
- M1: 解消（下の新しい M1 を除く）。`<w:tc><w:p/></w:tc>` に `Place::After` で `…</w:tbl><w:p/></w:tc>`、`Place::Before` でも同じ。ヘッダーは `…</w:tbl><w:p/></w:hdr>`。本文の末尾は `</w:tbl>` で終わる（段落を足さない）。
- m1: 解消。round 1 の変異 (a) キーを物理セル番号にする・(b) `above.extend(current)` を入れ直し、どちらも `create_table_refusals_are_atomic` が落ちることを確かめた。
- m2: 解消。`word/document.xml` 全体を挿入点の前後で比べる形になった（`diff_range` ではないが、part 全体の比較で同じことを確かめている）。
- n1: 解消。既定の `CellSpec` で `<w:tc><w:p/></w:tc>`。深さ検査も同じ `CellSpec::has_properties` を使う。

## Findings

### M1（Major）: セルの最後の子が非ブロック要素だと、末尾の段落を足さずにセルが表で終わる
- 根拠: `trailing_p = !container.is(w("body")) && pos == container.children().len()`（`crates/ooxml-docx/src/tables.rs` の `insert_table`）。
  本文 `<w:tbl>…<w:tc><w:p/><w:bookmarkEnd w:id="0"/></w:tc>…</w:tbl>` に `insert_table(Place::After(ParaRef::new(MAIN, 0)), &1×2)` が `Ok` で
  `<w:tc><w:p/><w:tbl>…</w:tbl><w:bookmarkEnd w:id="0"/></w:tc>` を書く（プローブで確認）。`w:commentRangeEnd` でも同じ。
  セルの最後のブロック要素が `w:tbl` になり、round 1 の M1 と同じ形（Word が求めるのは「最後のブロック要素が段落」）。
  python-docx・npm docx は表と段落を容器の末尾に足すので、この形にならない。範囲の終わりの印をセル直下に置く文書は Word 以外の生成元で普通にある。
- 修正案: 判定を「`pos` 以降の兄弟にブロック要素（`w:p` `w:tbl` `w:sdt` `w:customXml` `w:altChunk`）が無い」に変える
  （例: `!container.indexed_elements().any(|(i, e)| i >= pos && is_block(e))`）。段落は表の直後（`pos + 1`）に入れたままでよい。
  `create_table_trailing_paragraph` に `bookmarkEnd` で終わるセルのケースを足す。

## 確かめて問題なかったこと
- 返り値: `<w:tc><w:p>A</w:p></w:tc>…<w:p>X</w:p>` で 1×2 を `After` → `cells = [[1, 2]]`、足した段落が 3、X が 4。再読み込みの文字列は `["A","","","","X"]`、各 `cells` の `cell_ref` は新しい表を指す。
- 深さ: 足す段落は表より 4 段浅いので検査式（`path.len() + 5 + has_property`）は変えなくてよい。入れ子 26〜29 段のセル末尾で挿入と再読み込みが通る。
- Err ⇒ byte-identical: `check_insert_at::<P>` を表の書き込み前に呼ぶので途中失敗が無い。
- 容器の判定: `w:sdtContent`（本文・セル内とも）と `w:customXml` の中の段落は `UnsupportedContext` で拒否（byte-identical）。`mc:AlternateContent` の中の段落と `w:txbxContent` の中の段落はアンカーにできない（`NoSuchParagraph` / 外側の段落の後ろに入る）。
  セルの最後が `w:sdt`（ブロック）のときは段落を足さず、セルは `w:sdt` の中の段落で終わる。
- 末尾の空白テキスト（`<w:p/>\n  </w:tc>`）でも段落を足す。
- 他の open PR と触るファイルの重なりは round 1 から変わらない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
