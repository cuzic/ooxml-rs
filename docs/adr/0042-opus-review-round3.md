# ADR-0042 レビュー（Opus, round 3）

対象: `docs/adr-0042-xlsx-row-writer` @ b2b45169（`docs/adr/0042-xlsx-row-writer.md` revision 3）

round 2 の指摘が revision 3 で解消したかを確かめ、revision 3 で新しく書かれた部分（§1 の private な workbook の
3 項目、§4 の finish での sst の組み立て、§7 の finish での組み立て、§8 の 64 MiB の予約とロールバック、§9 と §8 の
整合、§10/§13）をコードに照らして検証した。ビルドはしていない（コードを読み、grep した）。§13 の owner の決定は
前提として扱い、それと矛盾する記述だけを見た。

## 結論（先に）

round 2 の Major 2 件は解消した。M1 は、sst の XML 全体を finish で 1 回組み立てて private な workbook の通常の
part にし、その分を §8 に数える形で閉じた。M2 は、OQ1 の事実を直したうえで owner が答え直した（§13）。
revision 3 で足された記述から Blocker と Major は見つからなかった。残りは Minor 4 件（§8 の予約の計算、poison の
原因の書き方、ファイルサイズの事実誤り、ハイパーリンクと結合の二乗の時間）と nit 2 件で、どれも W1–W3 の
タスク仕様か post-acceptance note で直せる。converged: yes。

## 前ラウンドの解消状況

- M1（sst の仕組み）: 解消。§4 は「finish で表全体の XML を 1 回組み立て、private な workbook の通常の part として
  書く」に変わり、§8 は表の XML とその圧縮後のコピーを数える。template に `xl/sharedStrings.xml` があるので
  （`template/blank.xlsx`）、part を置き換えるだけで済み、rels も content type も足さなくてよい。chunk の規則が
  登録されていないので、`Package` はこの part を 1 本のストリームとして書く。4 GiB を超えても
  `needs_large_file`（`package.rs:881`）が ZIP64 にするので、panic する経路はない。
- M2（OQ1 の前提）: 解消。§13 OQ1 は「openpyxl 3.1.5 はどちらのモードでもインライン文字列を書く」という事実に
  基づいて書き直され、owner が Inline を選んだ。§10 と §4 はこの決定と一致する（openpyxl の互換 API は Inline、
  native の `RowWriter` は Shared）。
- m1（header のチャンクの挿入）: 解消。§7 は、新しいバッファに local header と header のチャンクを書き、その後に
  spool をつなげてから spool を解放する。§8 はこの 2 つ目のコピーを数えている。
- m2（finish で足される部分と圧縮後のサイズ）: おおむね解消。header と footer に 64 MiB を予約し、それを超える
  呼び出しを拒否する形になった。予約の計算に残りがある（m1）。
- m3（private な workbook の拒否とセルの経路）: おおむね解消。§1 に、リンクのテキストを渡さないことと、merge が
  覆われるセルを確かめないことが書かれた。§3 の文言と、finish で `sheetData` が空であることを確かめる点は
  残っている（n1）。
- m4（poison）: おおむね解消。§1 に書かれたが、原因が「panic」に限られている（m2）。
- m5（符号化の後の拒否のロールバック）: 解消。§8 は、行を確定する前に上限を確かめ、拒否した行が足した文字列を
  捨てるとしている。`SharedTextWriter::encode_row` の checkpoint と drain（`streaming.rs:141`）を crate 内で
  分けて使えば実装できる。
- n1（既存の呼び出しの名前）: 解消（`add_sheet`、`set_defined_name`、`set_core_text_property`）。

## Findings

### m1（Minor）: 64 MiB の予約を header と footer が使い切ると、圧縮による増分を吸収する余地がなくなる。また、拒否の判定方法が書かれていない
- 根拠: §8 では、行のテキストは `u32::MAX − 64 MiB` 未満、header と footer は合わせて 64 MiB 未満に抑えられる。
  そのため全体のテキストは `u32::MAX` 未満になる。ただし、「圧縮後のサイズも、stored block の最悪の増分
  （64 KiB ごとに 5 バイトと、チャンクごとに 5 バイト）が予約よりずっと小さいので収まる」という主張が成り立つのは、
  予約がまだ残っている場合だけである。行のテキストが上限の直前まであり、header と footer も 64 MiB の直前まで
  あるとする。この場合、圧縮できないテキストでは約 330 KB 増え、`u32::MAX` を超える。`ChunkedEntry` には
  `write_fresh` のように `start_file` で書き直す経路がないので、`one_entry_zip` の `expect("below ZIP32_LIMIT")`
  （`chunked.rs:421`）で panic する。現実の入力では起きないが、§8 の算術は正しくない。
- もう 1 点、列の設定、結合、ハイパーリンクの呼び出しで「header と footer が 64 MiB を超える」ことを、どうやって
  拒否するかが書かれていない。private な workbook には取り消しの手段がないので、適用してから測ることはできない。
  一方、呼び出しのたびにシートの part を直列化して測ると、時間が二乗で増える。
- 修正案: header と footer の上限を予約より小さくする（例えば 32 MiB）か、finish で「テキストの長さと増分の上限の
  合計が `u32::MAX − 30 − 名前の長さ` 未満」を確かめる。呼び出しの前に、引数から求めた上限の見積もり
  （属性の値の長さをエスケープ後で数えたものと、固定のバイト数の合計）を積算して判定する、と書く。

### m2（Minor）: private な workbook は、panic しなくても適用の途中の失敗で poison される
- 根拠: §1 には「A panic in the private workbook poisons it」とある。しかし既存の呼び出しは、計画が通った後の
  適用で `Err` が出ると、panic しなくても poison され、`Err(Poisoned)` を返す。該当するのは `poisoning`
  （`range.rs:55`、merge・autofilter・hyperlink が通る）、`add_differential_format` などの style の install
  （`setters.rs:724`）、構造の編集の `finish`（`sheet_ops/mod.rs:937`、`add_sheet` が通る）、再索引
  （`workbook.rs:612`）である。その場合、§5 の「A rejected call on the private workbook leaves it byte-identical
  by that call's own guarantee」は成り立たない。S, c, T と S, T の等式も同じである。
- 修正案: §1 と §5 を「private な workbook が `Err(Poisoned)` を返したとき（適用の途中の失敗、または捕まえた
  panic）、writer も以降すべて `Err(Poisoned)` を返す。§5 の等式はその場合を除く」と書く。writer は、panic を
  待たずに、private な workbook の `Err(Poisoned)` をそのまま自分の poison にする。

### m3（Minor）: 「Shared のほうがファイルが小さい」は Appendix A と逆である
- 根拠: §4 は Shared について「gives the smallest file」と書き、§13 OQ1 (B) は「a file about 3% smaller in the
  spike」と書いている。しかし Appendix A では P-sst が 3,927,447 B、P-inline が 3,814,464 B で、spike の
  ワークロード（すべて異なる文字列）では Shared のほうが約 3% 大きい。文字列が繰り返されるときは Shared のほうが
  小さくなる。owner が選んだのは Inline なので、決定には影響しない。ただし、native の既定を Shared にする理由の
  1 つが事実と合わない。
- 修正案: 「文字列が繰り返されるときは小さい。spike のようにすべて異なる文字列では約 3% 大きい」と直す。

### m4（Minor）: ハイパーリンクと結合を private な workbook に通すと、呼び出し 1 回の時間が既存の数に比例する
- 根拠: `set_hyperlink_inner`（`hyperlink.rs:208-216`）は、呼び出しのたびにシートの木にあるすべての
  `<hyperlink>` の `ref` を `CellRange::parse` して重なりを調べる。`merge` は `ctx.merges` を走査する。
  1 行に 1 つのリンク（URL の列）を 10 万行分書くと、parse が約 5×10⁹ 回になり、§9 の目標の桁（1 秒）を
  大きく超える。§8 はメモリだけを数え、§9 のワークロードにはリンクがないので、この点はどこにも書かれていない。
- 修正案: §8 か §11 に、リンクと結合の数に対する時間の増え方を書き、測る（目標は置かない）。あるいは、W3 で
  writer が自分の重なりの索引を持ち、private な workbook には重なりがないことがわかっている呼び出しだけを渡す。

### n1（nit）: §3 の文言と `sheetData` の確認（round 2 m3 の残り）
- §3 の「Their refusals are those of the existing calls」には、§1 で書いた例外（merge が覆われるセルを確かめない）
  への参照がない。また、既存の呼び出しの名前は `merge_cells` ではなく `merge` である。
- round 2 m3 の修正案にあった「finish で `sheetData` が空であることを確かめ、空でなければ内部エラーにする」が §7 に
  ない。§1 の「stays empty」を実装の不変条件として確かめる一文を足す。

### n2（nit）: §9 の内訳と Inline の sst
- §9 の 24 MiB の内訳に、§8 の「finish でもう一度持つ 1 シート分の圧縮後のバイト」が入っていない。足しても
  約 3.8 + 3.8 + 出力の `Vec` とその再確保の重なり（最大で約 6 MiB）+ 1 MB で 16 MiB 程度なので、目標は変わらない。
- Inline では「keeps no table」だが、template の空の `xl/sharedStrings.xml` が残る。それを残すのか、
  `prune_empty_template_shared_strings` で消すのかを書く。Shared で置き換えるときに `count` と `uniqueCount` を
  書くかどうかも書く。

## 確かめたこと（問題なし）

- `LinkOptions::text` が `None` のとき、`set_hyperlink` はセルを書かず、`<hyperlinks>` と rels だけを変える
  （`hyperlink.rs:231-262`）。`merge` の `MergeWouldHideValues` は、空の `sheetData` では何も拒否しない。
  どちらも §1 のとおりである。
- `Workbook::to_bytes` は `check_poisoned` の後に `pkg.to_bytes` を呼ぶだけで、sst の要らない項目を消すことはない。
  finish で置いた sst は、そのまま書かれる。
- §13 と本文の整合: OQ1（openpyxl は Inline、native は Shared）は §4・§10 と合う。OQ2（呼び出したスレッドで
  deflate する）は §7 の「later group の行が来たときに渡す」と合う。M1 の範囲は §2 と合う。幅の広い行は §8 と合う。
- §9 の 24 MiB は、§8 の項目（2 つ目のコピーを含む）を足しても収まる（n2）。

## Owner questions

なし。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 2）
