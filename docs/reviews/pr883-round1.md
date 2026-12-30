# PR #883 レビュー（Opus, round 1）

対象: impl/opx-m3-rich-text @ 23bf4cb9ea6d8ee6f8546aa4910cc19872a34b7e

## 結論（先に）
Blocker と Major は無い。`CellCall::RichStringDeclared` は `RichString` が出てくるすべての場所で同じ規則に乗っている
（`fields()` = CONTENT、`plan_call`、`apply_seq`、oracle 1 と POI の生成器、`range_case_s`、DT-1 の表）。それ以外の
`RichString` の扱い（normalize の N1、shadow、`cell_state` の比較、sharedStrings の再利用）は variant を見ずに
CellOp・描画したバイト列・`fields()` で決まるので、追加の分岐は要らない。Minor が 4 件ある（ADR-0024 の表、
読めない run font で chunk 全体が失敗すること、拒否された構造編集・merge で記録が消えること、`copy_worksheet`）。
converged: yes。CI は未完了（Rust・Python binding・LibreOffice が pending）なので、マージは CI 全緑を待つ。
`oracle1_with_structural_chart_sheets` の失敗は main の #878 で、この PR の指摘にはしない。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（指摘なし）
- **variant の網羅**: `grep RichString|Lit::Rich` を crates 全体にかけた。`RichString` が match されるのは `op.rs` の
  `fields`（L706）、`plan_call`（L801）、`apply_seq`（L990）と、oracle1・poi の `Resolver::lit` だけで、どこにも
  `RichStringDeclared` が並んでいる。history、splice、bisim、oracle_strength の生成器は `RichString` も作っていないので、
  そろっている。N1 の折り畳みは `fields()` だけを見る（「unconditional full」）。
- **plan の同値性**: `plan_declared_rich_write` は `plan_rich_write` と同じく、空の run 列・空の run・32767 単位超・
  不正な XML 文字・`Format::validate` を拒否し、sst があれば `plan_content`（キーは描画したバイト列）、無ければ
  `InlineRich` にする。宣言していない name と size は既定値に戻してから検証するので、空の name が検証で落ちない。
  `fields` が違えば描画したバイト列も変わるので、sst の再利用で別の run 列と取り違えることはない
  （`sz` を宣言した 11pt と宣言していない run は別の `si` になる）。`rich_state_of_runs` は `build_run` を通るので、
  C1 report の比較も `fields` を反映する。
- **`rPr` の要素の順序**: `CT_RPrElt` は `xsd:choice maxOccurs="unbounded"` なので、どの順でもスキーマ上は正しい。
  `build_rpr` の順序（Excel・rust_xlsxwriter の順）は変わっておらず、上流の `InlineFont.__elements__` の順
  （rFont, charset, family, b, …）とはバイト列が違うが、意味は同じ。G-W5 の `build_font_with`（`styles.rs` L3282-）と
  同じく、bit の立っていない `name`/`sz`/`condense`/`extend` は書かず、`outline`/`shadow` の bit は書き込みで無視される。
  Python 側はその 2 つを先に拒否する。
- **上流 3.1.5 との比較**（PyPI の wheel を信頼しない入力として読んだ）: `TextBlock.to_tree` は空の `InlineFont()` でも
  `<rPr/>` を出し、文字列の要素は `rPr` を出さない。この PR の `None`/`Some(fields=0)` の扱いと一致する。`b`/`i` は
  `NestedBool(to_tree=_no_value)` なので False は書かれない（Open question 2 のとおり）。`strike`/`condense`/`extend` が
  `False` だと上流は `val="0"` を書くが、この PR は拒否して § 10 に記載している。読み込みでは、
  `reader/strings.py` の 1 run・フォント無しの規則と、`_reader.py` の `parse_richtext_string`（inline）の両方に
  `_rich_value` が合っている。
- **Python のセッション記録**: `Cell._set`（値と ArrayFormula）、`append`（成功後だけ記録）、`merge_cells`（anchor 以外）、
  `_axis` の構造編集が `_rich` を消す。スタイルの書き込みと rename は残す。`iter_rows`/`values` は `_read` を通るので
  `_rich` を見る。`remove` は proxy ごと捨てる。`rich_text` の flag は `Workbook` の slot に持たせ、`_read_native` でだけ参照している。
- **Err ⇒ byte-identical**: Rust（`rich_declared.rs` の 5 種類と `current_seq`）と Python（フィールド・数値・空の run）の両方にある。

## Findings

### m1（Minor）: ADR-0024 の操作表に `set_rich_string_declared` が無い
- 根拠: ADR-0024 §4.1 の「Cell content」行（L1890）と N1 の「unconditional full」行（L3461）は `set_rich_string` を
  挙げているが、新しい Part A のメソッドと `CellCall::RichStringDeclared` は載っていない。ADR-0039 M2 で op を追加したときは、
  ADR-0024 に post-acceptance note「Three ops for ADR-0039 M2」を書いた（L1602）。今回の記録は ADR-0039 の note と
  PR 本文だけにある。挙動は `fields()` で決まるので正しい。
- 修正案: ADR-0024 の 2 つの表に `set_rich_string_declared` を足すか、1 行の post-acceptance note を書く
  （「content op、unconditional full、`RichString` と同じ規則。ADR-0039 M3 RT」）。

### m2（Minor）: `rich_text=True` のとき、表せない run font が 1 つあると、その chunk の全セルが読めなくなる
- 根拠: `declared_rich_text_runs`（`registry/read.rs` L131）は、`read_font_with` が `None` を返す `rPr` を
  `NotExpressible` にする（たとえば `rgb` と `tint` を両方持つ `color`、`rPr` 上の属性、未知の子要素、`val` の無い `rFont`）。
  `Journal::declared_rich_text` はそのエラーを `?` で返し、`_read_native` は `FormulaUnavailable` 以外を再送出する。
  そのため、`iter_rows` の prefetch（`_PREFETCH_CHUNK` 行分）にあるプレーンなセルまで読めなくなる。上流はどの `rPr` でも読む。
  エラーが出るので黙った誤りではなく、そういう入力も稀なので Minor にした。
- 修正案: 読めない run を持つセルはプレーンな文字列にするか、ADR-0039 M3 の DV/CF の規則
  （「表せないものはアクセスしたときに `UnsupportedFeatureError`」）に合わせて、そのセルだけを失敗させる。
  どちらにしても § 10 に 1 行足す。

### m3（Minor）: 拒否された構造編集・merge・ArrayFormula の書き込みでも、`_rich` の記録が消える
- 根拠: `_core.py` の `_axis`（L700-703）、`merge_cells`（L633-638）、`Cell._set` の ArrayFormula 分岐（L234-236）は、
  `_rich` を `finally` で消している。ネイティブが拒否するとファイルは変わらない（バイト列も同一）が、それまで
  `CellRichText` を返していたセルが、flag が無ければプレーンな `str` を返すようになる。`_cache` は読み直せる
  キャッシュだが、`_rich` は flag が無いときに `CellRichText` を返せる唯一の情報源なので、消すと取り戻せない。
  M3 の共通規則「拒否してもセッションは使える」に照らすと、読める値の型が変わるのは望ましくない。
- 修正案: `_rich` の消去を成功した経路に移す（`finally` の外、`append` の記録と同じ書き方）。拒否されたときに記録が
  残ることを確かめる pytest を 1 本足す。

### m4（Minor）: `copy_worksheet` の複製先で `CellRichText` を読めない
- 根拠: `Workbook.copy_worksheet`（L935-943）は新しい proxy を作るだけなので、複製先の `_rich` は空のままになる。
  flag が無ければ、複製先のセルはプレーンな `str` を読む。上流の `WorksheetCopy` はセルの `_value`
  （`CellRichText`）を複製する。§ 10 にも known-differences にも載っていない。
- 修正案: 成功した後に、元の `_rich` を（上流と同じく `copy` して）複製先の proxy に写す。または § 10 に 1 行足す。

### n1（nit）: oracle 1 と POI の `lit_s` で、`Rich` の分岐の半分が `RichDecl` に変わった
- 根拠: 重み 3 の分岐が `any::<bool>()` から `(0u8..4)` に変わった。`lit_s` を共有する bisim、normalized、view などの
  永続 seed では、`Rich` を引いていたケースが `RichDecl` になることがある。既知の回帰は明示的なテストにもなっているので、
  実害は小さい。
- 修正案: 対応は要らない。気になるなら `RichDecl` を別の分岐（重み 2 など）にして、既存の分岐を元のままにする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 1）
