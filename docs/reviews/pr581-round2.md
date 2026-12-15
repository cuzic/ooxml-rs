# PR #581 レビュー（Opus, round 2）

対象: perf/xlsx-rename-sheet-scan @ e03eb77e1691cb63b20418fefbf9403c6746e038

## 結論（先に）
m1 は直った。M1 は直した綴り（`Q<x/>ux`）では直ったが、穴は 2 つ残っている。
(1) 「要素の連結テキストはタグ除去テキストの部分文字列」という主張が成り立たない。`RawNode::text()` は**直下の**テキスト子だけを
連結し、子孫のテキストは入れない。ところが `char_data` は子孫のテキストも残す。
(2) `char_data` の引用符の追跡が、先頭の PI（宣言扱いで hazard を免除される）の中の `'` で開いたまま残り、文書の残りを丸ごと捨てる。
どちらも main と結果が変わる（拒否が `Ok` になる、書き換えが漏れる）。converged: no（Major 2）。

## 前ラウンドの解消状況
- M1: 一部だけ解消。`Q<x/>ux!A1` と `Q<x a="1"/>ux!A1` は、9 か所すべてで On == Off になった（下のプローブ）。
  ただし、テキストを持つ子要素で分断した場合と、先頭 PI がある場合は残っている（M1・M2）。
- m1: 解消。`an_unparsable_pivot_cache_refuses_even_when_quiet` は、part が quiet であることと拒否の文言の両方を確かめている。

## Findings

### M1（Major）: テキストを持つ子要素で分断された数式は今も quiet になる（`Ok` での黙った誤り・拒否の消失）
- 根拠: 一時プローブ（コミットしない）。`scan_prefilter_tests.rs` の `case`/`outcome` を使い、シートは `Host`/`Qux`/`Zed`、
  `rename_sheet("Qux", "Renamed")` を `Mode::Off`（main の経路）と `Mode::On` で比べた。

  | 綴り `f` | 置き場所 | Off（main） | On（本 PR） |
  | --- | --- | --- | --- |
  | `Q<x>zz</x>ux!A1` | CellFormula | `Ok`、1 件書き換え | `Ok`、0 件（`Qux!A1` が残る） |
  | 同上 | Validation / ConditionalFormat | `Err`（UnrewritableReference） | `Ok` |
  | 同上 | Chart `c:f` | `Err`（`c:f with child elements`） | `Ok` |
  | `Q<x a="1">zz</x>ux!A1` | 上と同じ 4 か所 | 同上 | 同上 |

  原因: `crates/ooxml-core/src/xml/node.rs:428` の `RawNode::text()` は、`children()` のうち `RawItem::Text` だけを連結する。
  `<f>Q<x>zz</x>ux!A1</f>` の `f.text()` は `Qux!A1` になる。一方 `char_data` はタグだけを除くので `Qzzux!A1` が残り、
  生バイトにも `qux` が無い。PR 本文と ADR note の「every element's joined text is a substring of it」は、子孫のテキストが
  間に挟まる場合に偽になる。追加したコーパスの `<x>{a}</x>{b}` は、前半が子要素の中にある形（`f.text()` は `ux!A1` で、
  main も名前を見ない）なので、この穴を突いていない。
- 修正案: `char_data` をやめ、hazard 判定で済ませる。「区切り文字（空白・`'` `"` `&` `<` `>`）以外の文字のすぐ後ろに、
  開始タグの `<`（後ろが `/` `!` `?` でないもの）がある」part は常にスキャンする。run が直下のテキスト 2 つにまたがるには、
  前半の直後に子要素の開始タグが来るしかない（コメント・PI は既に hazard）。こうすれば O(n) で、確保も要らず、M2 も起きない。
  コーパスには `{前半}<x>zz</x>{後半}` を足す。

### M2（Major）: 先頭の PI に閉じない引用符があると、`char_data` が文書の残りを捨てる
- 根拠: 同じプローブ。チャート part の本体を `<?foo '?><c:chartSpace …><c:f>Q<c:x/>ux!A1</c:f>…` にした
  （BOM 付き `\u{feff}<?foo '?>` も同じ結果）:
  - Off（main）は `Err`（`c:f with child elements`）、On は `Ok` 0 件。
  - 対照として、`<?foo ?>` と `<?xml version="1.0"?>` を前置したものは On == Off。

  `has_markup_hazard` は、位置 0 の `<?` を名前によらず免除する（`<?xml` かどうかを見ない）。PI の中身は任意の文字列なので、
  `'` が 1 つだけあっても整形式である。`char_data` は `<?` もタグとして扱い、引用符の追跡に入る。`?>` の `>` は
  引用符の中とみなされ、次の `'` まで（この例では文書の終わりまで）を捨てる。その結果、M1 で直したはずの `Q<x/>ux` まで見えなくなる。
- 修正案: M1 の修正案（hazard 判定）で一緒に消える。`char_data` を残すなら、免除を `<?xml` で始まる宣言に限り、
  `<?` は `?>` まで引用符を追わずに読み飛ばす。

### m1（Minor）: `char_data` の引用符の追跡を守るテストが無い
- 根拠: 手書き変異（コミットしない）として、`(None, c @ (b'"' | b'\'')) => quote = Some(c)` に `if false` を付けて
  追跡を止めた。この状態で `cargo test -p ooxml-xlsx --all-features --lib sheet_ops` を回すと 44 件すべて通る。
  一方、同じ変異の下でプローブすると `Q<x a=">"/>ux!A1` が CellFormula / Validation / Chart で On ≠ Off になる。
  テストの `cannot_mention(b"<a b=\"Q>\"/>ux", "Qux")` は、変異の有無で答えが変わらない（どちらも `true`）。
- 修正案: M1 の修正で `char_data` を消すなら、この指摘も消える。残すなら、コーパスに `Q<x a=">"/>ux!A1` を足す。

### n1（nit）: コーパスの `<x>{a}</x>{b}` の注釈が実態と違う
- 根拠: 注釈は「an element's text runs on across a child element」だが、この綴りでは前半が子要素の中にあるので、
  `f.text()` は後半しか含まない。分断のケースにはなっていない。
- 修正案: M1 の `{前半}<x>zz</x>{後半}` に置き換える。

## 確認したこと（問題なし）
- UTF-8: `char_data` が切り出す位置は `<` と `>` の直後か直前だけで、どちらも ASCII なので文字境界になる。
  `"`/`'` も ASCII で、複数バイト文字の途中には現れない。閉じないタグは `min(b.len())` で止まる。
- 属性値: タグ除去テキストからは消えるが、属性値はタグを含めないので run は生バイトにそのまま現れ、生バイト検索で拾える
  （`&#` は hazard、名前付きエンティティと空白の正規化は区切り文字）。プローブでも DrawingAttribute / Hyperlink / DefinedName は On == Off。
- エンティティによる分断（`Q&#x75;x`）は `&#` の hazard でスキャンされる。コメント・CDATA・DOCTYPE は `<!` の hazard。
  タグ名や属性名に run を含む part は生バイト検索で当たり、quiet にならない（保守側）。
- 速度: `char_data` は、生バイト検索で外れた part（= quiet 候補）にだけ走る。新しい全 part 走査は足されていない。
  ただし quiet 候補はほぼ全 part なので、各 part をもう一度読み、part と同じ大きさの `String` を確保する（+約 25 ms/100k）。
  M1 の修正案（hazard 判定）なら、この確保も無くなる。
- Err ⇒ byte-identical: `outcome` が拒否ごとに確かめている（m1 の新テストも `outcome` を通る）。
- 時計: ライブラリ経路に `Instant::now` / `SystemTime::now` は足されていない（main との差分を grep）。
- 干渉: `sheet_ops` に触る open PR は #276（停止中）のみ。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）
