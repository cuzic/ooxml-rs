# ADR-0042 レビュー（Opus, round 2）

対象: `docs/adr-0042-xlsx-row-writer` @ 2b201ab7（`docs/adr/0042-xlsx-row-writer.md` revision 2）

round 1 の指摘がどう解消されたかを確かめ、revision 2 で新しく書かれた主張（private な
`Workbook::new_empty_at`、core の `ChunkedEntry` と `Package::write_to_with_entries`、§8・§9 の数値、§13 の決定）を
コードと上流の openpyxl のソースに照らして検証した。ビルドはしていない（コードを読んで grep した）。

## 結論（先に）

round 1 の Major 6 件は、設計としてはおおむね解消した。D1 と同じバイトを作る手順（1 MiB までテキストを保持する、
footer を最後のグループに連結する、header を最後に渡して CRC を combine する、短い part は `start_file` で書く）は、
`chunked.rs` の `write_fresh`・`chunk_cuts`・`deflate_chunks` と矛盾せず、実装できる。
一方で、§4 の「sst は決して 1 本の `String` にならない」を支える仕組みが §7 に無い（round 1 M5 (4) が実は
解消していない）。また §13 OQ1 は「上流の openpyxl は write-only でも shared-string table を書く」という前提で
決めているが、CI が固定している openpyxl 3.1.5 はどのモードでもインライン文字列を書き、sst を書かない。
converged: no（Major 2）。

## 前ラウンドの解消状況

- M1（D1 と同じバイト）: 解消。§7 の手順は `chunk_cuts`（header は最初の `<row r=` の前まで、footer は最後の
  グループのチャンクに入る、全体が 1 MiB 未満なら `None`）と `write_fresh`（レベル 6 なら `start_file`、
  それ以外は 1 チャンク）に合う。`encode_row_inner` は `<row r="N"` で始まるので、`sheet_chunks::boundaries` の
  正規表現と切れ目が一致する。1 MiB の判定は header と footer を含む全体の長さで行うので、finish まで全体を
  持ってから決める必要がある。finish の時点でテキストがすべてそろうので、それは可能である。
- M2（要素の順序・`sheetPr`・rels）: 解消。`add_sheet` の `NEW_SHEET`（`sheet_ops/mod.rs:71`）は
  `<dimension ref="A1"/>…<sheetData/><pageMargins…/>` で、以降の設定は既存の lens が書く。シートの rels は
  `set_hyperlink` の `add_rel` が作る。
- M3（ZIP64）: ほぼ解消。行のテキストの上限で拒否すると決めた。残りは m2 に書いた。
- M4（core の入口）: 解消。`ChunkedEntry` と `write_to_with_entries` が入口になり、`ZipWriter` は core が持つ。
- M5（メモリ）: (1)(2)(3) は解消。(1) の「local header を予約して後で書き換える」には穴がある（m1）。
  (4) は解消していない（M1）。
- M6（別の writer の id）: 解消。writer ごとの識別子を持たせ、行のスタイルも `StyleId` で受け取る。
- m1: 解消（§13 OQ2 で、呼び出したスレッドで deflate すると決めた。1 グループは約 0.4 MB で、D2 の 4 MiB の
  閾値より小さいので、`deflate_chunks` はもともと worker を 1 つしか使わない）。
- m2: 一部解消。private な `Workbook` を持つと決めた。ただし、既存の呼び出しが返す `Err(Poisoned)` の扱いが
  §5 に無い（m4）。
- m3–m9, n1, n2: 解消。

## Findings

### M1（Major）: §4 の「sst をバッチで書き、1 本の `String` にしない」を §7 の仕組みでは実装できない
- 根拠: §7 の core の入口は `ChunkedEntry` だけで、その振る舞いは D1（`ChunkKey` のグループ、1 MiB まで保持、
  それ以降はグループごとの full flush）に固定されている。`xl/sharedStrings.xml` には chunk boundaries が登録されて
  いない（`workbook.rs:368`/`:458` は `CT_WORKSHEET` だけ）ので、`Package` が書く sst は、レベル 6 なら
  `start_file` による 1 本のストリーム、それ以外なら 1 チャンクである（`write_fresh`）。
  `items_xml` のバッチを `ChunkedEntry` に渡すと、1 MiB を超えたところでグループごとに deflate され、
  `Package` が書くバイトと一致しない。一致させようとすると全体を保持するしかない。
  private な workbook の `set_part` に入れる場合も、sst の全体が 1 本の `Vec` になる。つまり §4 と §8
  （「one batch of `items_xml` at finish」）の主張を支える仕組みがない。実装者が 2 つ目の core の入口を作るか、
  全体を保持するかを決めることになる。#1000 の負荷では 10 万件 × 約 45 B で約 4.5 MB になり、
  spool と出力の `Vec` が最大になる finish の時点で、これが加わる。
- 修正案: `write_to_with_entries` に、テキストを順に受け取って `start_file` と `write_all` で書く 2 つ目の種類
  （`StreamedEntry` など。D1 の短い part と同じバイトになる）を足すと書く。レベル 6 以外のときに 1 チャンクの
  `deflate_chunk` をストリームで実装するかどうかも書く。もしくは §4 のバッチの主張を取り下げ、sst のテキスト全体を
  §8 に数える。

### M2（Major）: §13 OQ1 は、上流の openpyxl の挙動を取り違えた前提で決められている
- 根拠: CI が固定している openpyxl 3.1.5（`bindings/python/requirements-ci.txt:3`、`ci.yml` の 456・483・538 行）の
  `openpyxl/cell/_writer.py` の `_set_attributes` は、文字列のセルに必ず `t="inlineStr"` を付ける。
  `etree_write_cell` と `lxml_write_cell` はどちらも `<is><t>` を書く。`writer/excel.py` は sst の part を書かない。
  これは write-only モードでも通常のモードでも同じである（確認したのはローカルの venv にある 3.1.5 の
  site-packages）。したがって「upstream openpyxl writes a shared-string table in write-only mode too, so the file
  matches what the script's author gets from openpyxl」は誤りで、OQ1 自身の基準に従えば (B) Inline のほうが
  上流と同じファイルになり、メモリも一定になる。一方、ooxml-rs の通常の openpyxl 互換パスは sst を書く
  （ADR-0039 の 583 行の表）。そのため、Shared を選ぶ理由は「ooxml-rs の非 write-only の出力と揃える」になる。
  これは revision 2 が書いた理由とは別のものである。
- 修正案: OQ1 の選択肢の説明を事実に合わせて書き直し、owner に聞き直す（下の owner question）。
  「推奨した選択肢で進める」という常設の指示は、前提が正しいことを条件にしている。

### m1（Minor）: header のチャンクは最後に渡されるが、ストリームの先頭に置く必要がある
- D1 のストリームは header のチャンクから始まる（`deflate_chunks` は `ranges` の順に `stream` へ足す）。
  §7 の「spool を最初から one-entry zip の形で作り、local header だけ予約して finish で書き換える」では、
  圧縮後の長さがわからない header のチャンクを入れる場所がない。finish で local header と最初のグループの間に
  挿入すると、spool 全体の memmove が起きる。容量が足りなければ再確保してコピーする。central directory と EOCD を
  spool の後ろに足すと、ここでも再確保が起きうる。バイトは変わらず、§9 の 24 MiB にも収まる見込みだが、
  「no second copy」は書かれた手順のままでは成り立たない。挿入（`Vec::splice`、容量を予約する）と見積もりを
  §7 と §8 に書く。

### m2（Minor）: §8 の上限は行だけを見ており、finish で足される部分と D1 の圧縮後サイズの guard を見ていない
- footer（結合範囲・ハイパーリンク）と header（列の設定）は、行の後でも増やせて、finish で連結される。
  行がすべて受理された後に、全体が `u32::MAX` を超えうる。§5 は finish が拒否するものとして「シートが 0 枚」
  しか挙げていない。
- `write_fresh` には、圧縮後の `stream.len() + 30 + name.len() < limit` という guard もある。これを超えると
  `start_file` で書き直す。`ChunkedEntry` はテキストを捨てているので、この経路を再現できない。さらに
  `one_entry_zip` は `expect("below ZIP32_LIMIT")` で panic する。ほぼ圧縮できない約 4 GiB のテキストでしか
  起きないが、§8 の上限を圧縮後のサイズにもかけるか、上限に余裕を持たせる。そして、finish が拒否するものに
  「全体が上限を超える」を加える。

### m3（Minor）: private な workbook には行が無いので、内容に依存する拒否が効かない。セルを書く経路も塞ぐ必要がある
- `merge` の `MergeWouldHideValues`（`range.rs:503` の doc）は、spool の値を見ないので何も拒否しない。
  §3 の「Their refusals are those of the existing calls」は、この点で成り立たない（Excel が開けないファイルに
  なるわけではない）。§3 の書き方を直す。
- `set_hyperlink` の `LinkOptions::text` は、private な workbook の `sheetData` にセルを書く。そうすると
  header と footer の切れ目（空の `sheetData`）が壊れる。writer がセルを書くオプションを渡さないことと、
  finish で `sheetData` が空であることを確かめる（空でなければ内部エラーにする）ことを §7 に書く。

### m4（Minor）: private な workbook が poison されたときの扱いが §5 に無い（round 1 m2 の残り）
- `Workbook` は適用の途中で失敗すると poison され（`workbook.rs:612`）、以降の編集と `to_bytes` はすべて
  `Err(Poisoned)` を返す。その場合は「S, c, T の finish が S, T の finish と等しい」が成り立たない。
  §5 の panic の扱いと同じく、「private な workbook が `Poisoned` を返したら、writer も以降 `Poisoned` になる」と書く。

### m5（Minor）: 符号化の後に拒否した行は、`SharedTextWriter` の既存のロールバックでは戻らない
- `SharedTextWriter::encode_row` が戻すのは、符号化そのものが `Err` を返したときだけである。§8 の上限で拒否される
  行は符号化に成功している（テキストの長さは符号化した後でないとわからない）。その行が intern した文字列は
  sst に残る。crate 内に checkpoint と truncate を設けることを W1 に書く。§11 の §5 のテストがこれを捕まえる。

### n1（nit）: 既存の呼び出しの名前
- §1 の「sheets through `add_worksheet`」は誤りである。`new_empty_at` の workbook で使うのは `add_sheet`
  （`sheet_ops/mod.rs:1125`）で、`add_worksheet` はテンプレートの `Sheet1` を返すだけである。
  `define_name` と `set_properties` は writer の新しい名前で、既存の呼び出しは `set_defined_name` と
  `set_core_text_property` である。どちらの名前かがわかるように書く。

## 確かめたこと（問題なし）

- `new_empty_at`（`workbook.rs:391`）、`add_sheet`、`set_sheet_state`（`Error::LastVisibleSheet`）、`freeze_panes`、
  `set_column_width`/`hidden`/`outline`/`style_index`、`merge`、`set_hyperlink`、`set_autofilter`、
  `set_defined_name`、`set_tab_color`、`set_full_calc_on_load`、`set_core_text_property` は存在し、
  ADR が挙げた拒否を返す。`Workbook::to_bytes` は `pkg.to_bytes` と同じ経路である（`write_to_with_entries` が
  保存時の処理を飛ばすことはない）。
- §9 の比率: 1.29/1.16 = 1.11、1.10/1.16 = 0.95。各回の比は 0.88–1.35 で、Appendix A と合う。
- §8 の 1 グループ約 0.4 MB（1 行約 380 B × 1,024）。24 MiB の見積もりは、spool 約 4 MiB、出力の `Vec` 約 4 MiB と
  その再確保の重なり、保持分 1 MiB、scratch で、m1 の挿入を含めても収まる。
- 確かめていないこと: spool が 4 GiB 未満でも archive 全体が 4 GiB を超えるとき、zip の `raw_copy_file` が
  central directory に ZIP64 の offset を書くかどうか（§8 は書くとしている）。W1 で、小さい上限を使うテストでは
  確かめられない。

## Owner questions

- OQ1（やり直し）: `Workbook(write_only=True)` の文字列の既定をどうするか。(A) Shared: ooxml-rs の通常の
  openpyxl 互換の出力と揃い、ファイルが小さい。ただし上流の openpyxl 3.1.5 とは違うファイルになり、メモリは
  distinct な文字列の数に比例する。(B) Inline: 上流の openpyxl 3.1.5 と同じく `t="inlineStr"` で、メモリは一定になる
  （rust_xlsxwriter の constant_memory とも同じ）。M2 の事実から、推奨は (B) に変わりうる。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 5 / nit 1）
