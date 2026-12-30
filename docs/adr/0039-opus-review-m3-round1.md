# ADR-0039 § "M3 scope" レビュー（Opus, round 1）

対象: `docs/adr-0039-m3` @ `59e999b3`（PR #875。§ "M3 scope"、Milestones の M3 行、改訂履歴）

## 結論（先に）

M3 の単位の並びと、CF の `dxf` index を Rust の中に留める判断は成り立つ。dxfs は compact されず（ADR-0024 L2075、L2253）、
replay と rebase でも同じ番号になる。ただし、実装者が自分で決めることになる穴が 5 つある（M1〜M5）。
M1: DV の「save 時に書く」は、save が成功した後と、commit の後に書き込みだけが失敗したときの扱いを決めていない。
M2〜M5: H、CM、RT、IM の 4 単位で「Rust needed」が実際の Rust の API と合わない。
**converged: no**（Blocker 0 / Major 5）。

## Findings

### M1（Major）: DV の「save 時に書く」が、保存の後の状態を決めていない。2 回目の save が必ず失敗するか、後の `dv.add` が黙って消える

- 根拠:
  - `Journal::to_bytes` は commit する。出力が新しい Base になり、log は空になる。それより前への `truncate` は拒否される
    （`journal/public.rs` L112–117、`TruncateRefusal::BeforeCommit`）。`Journal::save(path)` は commit の後に `write_atomic` を呼ぶ。
    書き込みが失敗しても commit は済んでいる（L119–127「the commit itself has happened」）。
    そのため、書き込みの失敗で「flush の前まで truncate する」ことはできない。flush した DV は session に残る。
  - save が成功した後も、登録した DV を「pending」として持ち続けると、2 回目の save でまた `AddValidation` する。
    native は自分自身との重なりを `ValidationOverlap` で拒否する（`validation.rs` L263–269）。そのため、それ以降の save はすべて失敗する。
    逆に pending を消すと、save の後の `dv.add("B5")` はファイルに届かない。upstream は save のたびに `sqref` を読む
    （`worksheet/datavalidation.py` L143–147、`worksheet/_writer.py` L193–196）。§ 6 の fail closed に反し、黙って失われる。
  - save の前に `ws.data_validations.dataValidation` を読むと、upstream は登録したオブジェクトを返す。
    decision 3 の「ファイルからの snapshot」では、まだ flush していない DV が見えない。
  - DV を登録したシートが save の前に削除された場合の扱いも書かれていない。
  - `begin_call`/`end_call` は `pub(crate)` で（`public.rs` L596–608 の `multi_op_call`）、Python からは呼べない。
- 修正案: 次を本文に書く。
  (a) flush は新しい Rust の一括メソッド（例 `add_validations(sheet, &[(sqref, Validation)])`、1 call）で行う。
  (b) layer は `to_bytes` を呼んでから自分で書く（ファイルライクと同じ経路）。`to_bytes` が `Err` なら flush の前まで truncate する。
  `Ok` なら、flush した DV を「書いた `sqref`・フィールドの組」として記録する。ファイルへの書き込みが失敗しても記録する。
  (c) 書いた後の DV が変わったら、次の flush で `RemoveValidation(old)` と `AddValidation(new)` を同じ call で行う。
  またはその変更を `UnsupportedFeatureError` で拒否する。どちらにするかを決める。
  (d) 読み取りは、ファイルの DV（snapshot）と、まだ flush していない登録済みのオブジェクト（同じオブジェクト）を、登録順に並べたものにする。
  (e) シートが削除されたら、そのシートの pending を捨てる。
  own ケースとして、2 回の save、save の後の `dv.add`、save の前の読み取り、書き込みの失敗を加える。

### M2（Major）: H と CM の「置き換え」と「`= None`」が native の拒否に当たる。どう組み合わせるかが書かれていない

- 根拠:
  - `set_hyperlink` は、既にリンクのあるセルへの設定を `HyperlinkOverlap` で拒否する（`hyperlink.rs` L213–215）。
    `remove_hyperlink` は `ref` が完全に一致するリンクだけを消し、無ければ `NoSuchRule` を返す（L271–276）。
  - `add_note` は、既にノートかスレッドのあるセルを拒否する（`comments/mod.rs` L176）。`remove_note` も、ノートが無ければ失敗する。
  - upstream では `cell.hyperlink = x` と `cell.comment = c` は、いつでも置き換えになる。`= None` はリンクやコメントが無くても何もしない
    （`cell/cell.py` L238–239、L291–297）。範囲 `A1:B2` のリンクは、読み込み時に各セルへ複製される（`worksheet/_reader.py` L412–419）。
    そのため、その中の 1 セルだけを置き換えたり消したりできる。
- 修正案: 次を本文に書く。置き換えは、1 call の中で remove（または `remove_note`）と set（または `add_note`）を行う。
  対象が無いときの `= None` は op を出さない。範囲リンクの中の 1 セルへの書き込みは、`UnsupportedFeatureError` にするか、
  範囲を分割する Rust の処理を加えるかを決め、決めた方を書く。own ケースとして、再代入、無いときの `None`、範囲リンクの中のセルを加える。

### M3（Major）: コメントの `width`/`height` を表す Rust の API が無い

- 根拠: `NoteBox` にある設定は、inset、locked、lock_text、edit_as だけである（`comments/notes.rs` L37–48）。
  VML は常に `width:96pt;height:55.5pt` を書く（`comments/vml.rs` L306）。`note_box_fields` が返すのは insetmode、lock、位置、
  inset で、サイズは返さない（L528–556）。upstream は `width:{w}px;height:{h}px` を書き、既定値は 144×79 px である
  （`comments/shape_writer.py` L79–86、`comments/comments.py` L8）。本文の「(with the note box for width and height)」は、
  存在しない API を前提にしている。
- 修正案: 「Rust needed」の列に、`NoteBox` の幅と高さ（px）の書き込みと読み取りを加える。それまでは `height`/`width` が既定値以外なら
  `UnsupportedFeatureError` にする。既定値でも 96pt × 55.5pt（128 × 74 px）と 144 × 79 px で違うので、その差を § 10 に書く。

### M4（Major）: RT の native の run には、名前とサイズのあるフォントが必須。upstream の文書の例が書けない

- 根拠: `CellCall::RichString(Vec<(Font, String)>)`（`journal/op.rs` L475）では、すべての run に `Font` が要る。
  `Font` の `name: String` と `size: FontSize` は必須である（`registry/format.rs` L178–182）。
  upstream でよく使う形は 2 つある。書式の無い文字列の run（`rPr` を書かない）と、`InlineFont(b=True)` や `InlineFont(color=…)`
  （名前もサイズも無い）である。M2 の `Font(bold=True)` と同じ問題で、行の「a field it cannot write raises」に従うと、ほとんどの例で例外になる。
  読み取りについては、`Worksheet::rich_text` は `RichTextRun` を返し、宣言どおりの値を返すのは `declared_rich_text` だけである
  （`worksheet.rs` L1961–1972）。
- 修正案: Rust の不足として、run のフォントを `Option<DeclaredFont>` で書く経路（G-W5 の rich text 版）を挙げる。
  読み取りは `declared_rich_text` を使うと明記する。

### M5（Major）: `Image::natural_size` はピクセルではなく、画像の DPI で換算した EMU を返す。upstream と大きさが黙って変わる

- 根拠: `natural_size` は EMU を返す（`images/mod.rs` L194–197）。その換算には、PNG の `pHYs` と JPEG の JFIF density の DPI を使う
  （`images/header.rs` L40–44、L73–87、L105–116）。upstream の `img.width`/`img.height` は PIL のピクセル数で
  （`drawing/image.py` `self.width, self.height = image.size`）、EMU には常に 9525 倍で換算する
  （`utils/units.py` L62–64、`drawing/spreadsheet_drawing.py` `_check_anchor`）。72 dpi の PNG では、native は 1 px を 12700 EMU にするので、
  upstream より 4/3 倍大きくなる。`Ok` のまま、誤った大きさで書かれる。
  また、script が `ws.add_image` の前に `img.width = …` と書き換える使い方がよくある。その値を使うことが書かれていない。
- 修正案: Rust の不足として、ヘッダからピクセル数を返す API（例 `Image::pixel_size()`）を挙げる。
  `img.width`/`img.height` はその値で初期化する。`add_image` の時点の値に 9525 を掛けて EMU にする。own ケースとして、
  72 dpi と 144 dpi の PNG、add の前のサイズ変更を加える。

### m1（Minor）: CF の priority についての upstream の説明が違う。どの native API を使うかも決まっていない

- 根拠: upstream の `max_priority` は、既存の priority の最大値ではない。追加したルールの数を数える
  （`formatting/formatting.py` L61、L75–77）。ファイルから読み込んだルールも、1 つずつ `__setitem__` を通って数えられる
  （L110–114、`worksheet/_reader.py` L379–384）。priority が 1 と 7 のファイルでは、upstream の新しいルールは 3 になり、native の `max+1` では 8 になる。
  `Rule(priority=n)` の明示値は upstream ではそのまま使われ、重複も許される。native は重複を拒否する（`condfmt.rs` L572–576）。
  また upstream の `add` は、利用者のオブジェクトの `rule.priority` を書き換える。
- 修正案: `CfMode::Add` を使い、明示した priority は `with_priority` で渡す（重複は § 10 に書く）。
  native が付けた priority を Python の rule オブジェクトに書き戻す。ギャップのあるファイルについての差を書く。

### m2（Minor）: CF の `dxf` index をどこから得るかが書かれていない

- 根拠: Journal の `AddDxf` は index を捨てる（`journal/op.rs` L246、L1036 の `.map(drop)`）。`add_differential_format` は、同じ内容の
  dxf があれば再利用するので、index は `dxf_count` とは限らない（`registry/styles.rs` L1584–1588、L1845–1850）。
  index が保存結果と一致すること自体は正しい（ADR-0024 L2075、L2253。replay は同じ Base からの決定的な追記で、rebase でも番号を変えない）。
- 修正案: 「Rust needed」の列に、shadow に適用した後の index を返す処理（apply の戻り値を通す、または内容で探す）を書く。

### m3（Minor）: 「upstream はハイパーリンクをセルと一緒に動かす」は、保存されるファイルについては誤り

- 根拠: `Hyperlink.ref` は代入の時点で固定される（`cell/cell.py` L242–243）。writer は `cell.hyperlink` をその `ref` のまま追加する
  （`cell/_writer.py` L39–40）。そのため `insert_rows` の後のファイルでは、リンクは元の座標に残る。
  コメントは `cell.coordinate` で書かれるので、セルと一緒に動く（`comments/comment_sheet.py` L121–127）。
- 修正案: Structural edits の段落を直し、H の § 10 の項目に書く。

### m4（Minor）: DN の Rust の不足が「もし〜なら」という書き方になっている。実際にはどちらも足りない

- 根拠: `NameCall` には `Set` と `PrintRefs` しか無い（`journal/op.rs` L121–126）。`NameEdit` には `hidden` が無い。
  読み取りの `DefinedName.hidden` はある（`defined_names.rs` L33）。
- 修正案: 「Rust needed」の列に、削除と `hidden` の書き込みが要ると言い切る形で書く。

### m5（Minor）: RT の読み取りのうち、2 つが決まっていない

- (a) `rich_text=False` のときに run のあるセルを読むと、平文の `str` を返すこと。
- (b) session の中で `CellRichText` を書いた後に読むと何を返すか（upstream はそのオブジェクトを返す）。前者を本文に書き、後者を決める。

### m6（Minor）: done-when と画像の形式について

- 各単位が vendor する文書のページが書かれていない。ページごとに名前を書く。ページの無い機能は own ケースだけで済ませると書く。
- upstream は gif、jpeg、png 以外の画像を PNG に変換する（`drawing/image.py` `_data`）。native は BMP、EMF、WMF をそのまま入れる。この差を § 10 に書く。
- `PIL.Image.Image` を受け付ける場合、メモリ上で作った画像（`Image.new`）には符号化済みのバイト列が無い。
  そのときは PNG に符号化し直すと書く。

### n1（nit）: merge で覆われたセルへのリンクとコメントの代入

upstream の `MergedCell` では `hyperlink` と `comment` が読み取り専用のクラス属性なので、代入は `AttributeError` になる
（`cell/cell.py` L309–314）。native も `MergedCell` で拒否する。layer がどの例外を出すかを 1 行書く。

### n2（nit）: x14 の拡張と結び付いた dataBar

Excel 2010 以降は、dataBar に x14 の拡張を付けて書く。「x14 extension rules read as `UnsupportedFeatureError`」が、
2007 の部分まで読めなくするのかを書く。

## Owner への質問

無い。M1(c) の 2 つの案は、どちらも § 6 に反しない。ADR の作者が選んでよい。

## 判定

converged: no（Blocker 0 / Major 5 / Minor 6 / nit 2）
