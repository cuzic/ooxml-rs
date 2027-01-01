# ADR-0042 レビュー（Opus, round 1）

対象: `docs/adr-0042-xlsx-row-writer` @ 70b5b51a（`docs/adr/0042-xlsx-row-writer.md`）

作る判断そのもの（#1000 candidate 5、owner 承認済み）は対象外。設計がコードや既存 ADR と食い違う点、
実装者が決めなければならない穴、欠けている拒否とテストを探した。

## 結論（先に）

方向は妥当で、単位の分け方もおおむね健全。ただし §7 の「ADR-0030 D1 と同じバイト」は D1 の実装
（footer の扱い、1 MiB 未満の扱い、size guard）と合わず、§7 の footer の要素順は
スキーマ違反で Excel が修復を求める。ZIP64 の約束と §8 のメモリの主張は、ADR が使うと書いた仕組み
（`one_entry_zip` と `raw_copy_file`）では成り立たない。別の writer の `StyleId` を受け取ると、`Ok` を返したまま
ぶら下がった参照を書く。converged: no。

## 前ラウンドの解消状況

round 1 なので、前ラウンドの指摘はない。

## Findings

### M1（Major）: §7・§11 の「D1 と同じバイト」が D1 の実装と合わない
- 根拠: D1 の切れ目は行の前だけにある（`crates/ooxml-xlsx/src/sheet_chunks.rs`、`chunk_cuts`）。
  `</sheetData>` から `</worksheet>` までは最後の行グループのチャンクに含まれ、独立した footer チャンクはない。
  §7 は footer を別チャンクとして deflate すると書いている。また `chunk_cuts` は本文が 1 MiB 未満だと `None` を返す
  （`MIN_CHUNKED_LEN`）。その場合の書き方は、level 6 なら `start_file` による zip 自身の 1 本のストリーム、
  6 以外なら 1 チャンクになる（`write_fresh`、D4 note）。§7 のとおり行グループごとに deflate すると、
  1 MiB 未満の複数グループのシートでは §11 の「D1 の出力と等しい」が成り立たない。
- 修正案: 本文が 1 MiB に届くまでは XML 本文を保持する（届かなければ finish で D1 と同じく 1 本にする）。
  footer は最後のグループのバッファに連結してから deflate する。この 2 点を §7 に書き、§11 に
  「1 MiB 直前・直後」「level 6 と 6 以外」の等値テストを加える。

### M2（Major）: §7 の footer の順序がスキーマ違反で、header に `<sheetPr>` が無い
- 根拠: `reference/ecma-376-transitional-xsd/sml.xsd` の `CT_Worksheet` の順序は
  `sheetData, …, autoFilter, …, mergeCells, …, hyperlinks, printOptions, pageMargins, …` である。
  §7 は `</sheetData>`, `<mergeCells>`, `<hyperlinks>`, `<autoFilter>` の順に並べている。
  autoFilter を使うシートは、この順のとおりに実装すると Excel が修復を求める。§2 のタブの色と行のアウトラインの
  設定は `<sheetPr>`（`tabColor`、`outlinePr`）に入るが、§7 の header の一覧に `<sheetPr>` が無い。
  §2 で URL へのハイパーリンクを書くなら、シートの rels（`xl/worksheets/_rels/sheetN.xml.rels`）が要るが、
  §7 の part の一覧と zip 内の順序に入っていない。
- 修正案: header は `sheetPr, dimension, sheetViews, sheetFormatPr, cols, <sheetData>`、footer は
  `</sheetData>, autoFilter, mergeCells, hyperlinks, pageMargins` の順とし、XSD の順であることを明記する。
  シートの rels も §7 に加える。§11 に、M1 の全グループを使うシートを XSD で検証するテストを入れる。

### M3（Major）: ZIP64 の約束が、書かれた仕組みでは実装できない
- 根拠: `one_entry_zip` は ZIP64 を書かない（`chunked.rs` の `ZIP32_LIMIT`、`u32::try_from(...).expect(...)`）。
  D1 の size guard は、本文を `start_file` で書き直して回避している（`write_fresh` の末尾）。row writer は本文を
  捨てているので、この回避が使えない。行 1,048,576 × 列 16,384 は 4 GiB の本文を容易に超える。
  §7 の「ZIP64 is used when an entry … needs it」には、実現する手段が書かれていない。
- 修正案: 次のどちらかに決めて書く。(a) 単一エントリの helper に ZIP64 の local header、central directory
  と end record を足す。(b) 本文か圧縮後のサイズが `u32::MAX` に届く行を `Err` にする。(b) の場合は、
  どの呼び出しが拒否するかと §5 のテストを書く。どちらでも、`write_fresh` のように上限を crate 内部の引数にして、
  小さい値で試せるテストを §11 に入れる。

### M4（Major）: 使う core API と、zip を組み立てる場所が決まっていない
- 根拠: 「pieces already exist」とあるが、`chunked.rs` の `deflate_chunk`、`deflate_chunks`、`one_entry_zip`、
  `write_fresh` はすべて `pub(crate)` である。`write_fresh` はシート全体の本文を受け取る。
  `ooxml-xlsx` は `flate2` と `crc32fast` に直接依存していない。§1 の却下案は「事前に圧縮したチャンクを持つ
  core の part 種別」が要ると書くが、採用案がそれ無しでテンプレートの part とシートをどう一つの zip にまとめるか
  （`Package` を通すのか、`ooxml-xlsx` が `ZipWriter` を直接使うのか）を書いていない。
  これは §5 の決定性と §7 の等値にも効く。
- 修正案: 新しい `#[doc(hidden)]` の core の入口を §7 に書く。例えば「1 グループを §1 の規則で deflate して
  （bytes, crc, len）を返す」「チャンク列と combine 済みの CRC から 1 エントリを書く」。どの crate が
  `ZipWriter` を持つかも書く。

### M5（Major）: §8 のメモリの主張が、書かれた組み立て方と合わない
- 根拠:
  (1) 「spools are moved, not copied」とあるが、D1 の経路はストリームを `one_entry_zip` の `Vec` へコピーし、
  さらに `raw_copy_file` で出力へコピーする（D2 note もこの 2 回のコピーを挙げている）。1M セルの Inline では、
  spool 3.8 MB、1 エントリ分のコピー 3.8 MB、出力 `Vec` とその倍々の再確保が重なる。
  spike の 10.1 MiB はこの経路を通っていないので、16 MiB の目標に余裕があるとは言えない。
  (2) 1 グループの本文は約 100 KB ではなく約 380 KiB ある（ADR-0030 S2: 10 万行で 99 チャンク、平均 382 KiB）。
  これに加えて、最大のチャンクの bound と同じ大きさの scratch が要る。
  (3) 1 グループは 1,024 行で、列数には上限が無い。16,384 列の行が並ぶと数百 MB になり、「does not grow with
  cells otherwise」は成り立たない。
  (4) Shared では finish の時点で `items_xml` が sst 全体を 1 本の `String` に書き出す。この分が §8 に無い。
- 修正案: (1) 単一エントリの helper が出力の writer へ直接書くようにし（1 エントリ分のコピーを無くす）、
  見積もりを書き直す。(2)(3) 1 グループの見積もりを「本文で約 0.4 MB、列数に比例」と直す。
  (4) sst を書くときのピークを §8 に加える。

### M6（Major）: 別の writer の id や生の `u32` の style で `Ok` のまま壊れた参照を書く
- 根拠: `RowCell.style` と `RowLayout.style` は `Option<u32>` で、`encode_row_inner` は検査せずに `s="…"` を書く。
  §2 は行のスタイルを「`RowLayout` (existing)」と書いている。writer A の `StyleId` を writer B に渡すと、
  範囲外の xf 番号を `Ok` のまま書く。`SheetId` も同じで、別の writer の id だと黙って別のシートに書き込む。
- 修正案: `StyleId` と `SheetId` に writer ごとの識別子を持たせ、違う writer の id を `Err(InvalidArgument)` にする
  （§5 のテストを付ける）。行のスタイルは `RowLayout` の生の `u32` ではなく `StyleId` で受け取る。

### m1（Minor）: 行が届くたびに並列で deflate する方法が未定義
- D2 の閾値は part ごとの 4 MiB で、1 グループ（約 0.4 MB）ずつ届く row writer にはそのまま当てはまらない。
  次の 3 点が書かれていない。`append_row` の呼び出しの間もスレッドを生かしておくのか。複数のグループを溜めるのか
  （メモリが増える）。worker の panic を `Poisoned` にするのか。「may」のままでは実装者が決めることになる。

### m2（Minor）: styles の registry は `&mut Workbook` に依存している
- `Styles::activate(wb)` と `plan(wb, …)`（`registry/styles.rs`）は `Workbook` を前提にしている。§1 の
  「`Workbook` と状態を共有しない」と両立させるには、テンプレートの `Workbook` を writer の中に私的に持つことになる。
  そうするのか、拒否された `add_format` がその `Workbook` を poison しないことをどう保証するのかを W2 に書く。

### m3（Minor）: `RowValue::date` の書式が決まっていない
- `Cell::set_date` のように日付の数値書式を自動で付けるのか、呼び出し側に style を要求するのかが決まっていない。
  style の無い日付は、黙って数値として表示される。

### m4（Minor）: 必要な拒否が抜けており、存在しない制限を参照している
- シートが 0 枚のまま `finish` したときと、全シートを非表示にしたときの扱いが無い。どちらも Excel が開けない。
- §5 の「a limit (§8)」が指す制限は、§8 に書かれていない。

### m5（Minor）: §3 の行番号の書き方が曖昧
- 「above the last one」「at or below」の上下が、行番号の大小と逆に読める。API は 0 始まりなので、最後の行は
  1,048,575 と書く。

### m6（Minor）: `<dimension>` の「正確」の中身が決まっていない
- 次の場合の値が書かれていない。セルが 1 つも無いシート。style だけの空セル。layout だけの行。
  結合範囲やハイパーリンクを dimension に含めるか。

### m7（Minor）: テスト計画の穴
- 次のテストが無い。M1 の 1 MiB 境界と level。M3 の上限。同じ行を交互に書いた複数シートと、1 枚ずつ書いた
  シートのバイト一致。幅の広い行でのメモリ。W5 で使う openpyxl での読み込み。

### m8（Minor）: 単位の依存関係
- W1 の「row layout」は行の style を含むが、`StyleId` は W2 で入る。§9 の目標を W1 の受け入れ条件にするのかも
  書かれていない（baseline は W1 にある）。

### m9（Minor）: タイムスタンプの記述
- テンプレートの part は 2026-11-16 のタイムスタンプを持つ。そのまま raw copy するとその日付が残る。
  1980-01-01 になるのは新しく書く entry だけである。どちらにするかを書く（どちらでも決定性は保たれる）。

### n1（nit）: 文字列の長さの数え方と拒否の種類
- 32,767 は UTF-16 の単位で数えた値（`MAX_STRING_LEN`）で、返すのは `StringTooLong`。§6 の
  「characters」と「`InvalidArgument`」を直す。

### n2（nit）: §1 の例
- テンプレートを読むので `RowWriter::new()` は `Result` を返すはずだが、例に `?` が付いていない。

## Owner questions

- OQ1: Python の `Workbook(write_only=True)` の文字列の既定を Shared にするか。§9 のメモリの目標は Inline にしか
  かかっていない。openpyxl の write_only に合わせるか、rust_xlsxwriter の constant_memory（Inline）に合わせるか。
- OQ2: `parallel-deflate` のとき、`append_row` の呼び出しの間も worker スレッドを動かしてよいか（m1）。
  それとも、並列にするのは finish の時点だけにするか。

## 判定

converged: no（Blocker 0 / Major 6 / Minor 9 / nit 2）
