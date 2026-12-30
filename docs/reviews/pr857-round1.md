# PR #857 レビュー（Opus, round 1）

対象: loop-dg13 @ 0f464096f8e924de0ac7b78030045dba564c2a46

## 結論（先に）
3 つの reader は仕様（docs/tasks/dg13.md）どおりで、`format_section` と同じ解釈で読む。fixture 28 本で
`format()` → `format_section` → `format()` が全節で一致し、どの reader も panic せず、読むだけでは
`to_bytes()` が変わらない。inspect の `page` は plan の `Page` と同じ形（`w` `h` `orient` `margin{7}`）。
Blocker/Major は無い。converged: yes。

## 確認したこと
- 手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features` と clippy（`-D warnings`）が緑。PR の CI も全緑。
- 往復（プローブ、コミットしない）: `reference/fixtures/docx` の全 docx で各節を `format()` → `format_section(i, &f)` →
  再度 `format()`。値は全件一致。バイトが変わるのは `w:cols` だけ（n1）。ゲートで拒否される文書（TOC、保護、
  trackRevisions）はバイト不変。
- 未設定と既定値: `w:pgSz` に `orient` が無いと `orientation: None`（Set の中）で、writer の `None => remove orient`
  と対応する。`w:titlePg` の val 省略は true、`val="0"` は `Set(false)`、壊れた値は `Keep`。
- twips の範囲: `i64` で読んで `try_into` で型（`u32`、top/bottom は `i32`）に収まらなければ `Keep`。writer の
  `changed_twips` と同じ i64 解釈。
- numbering_ids は `w:num/@w:numId` を読み、`w:abstractNum` を拾わない（テストに abstractNumId 7 があり、出ない）。
  numbering part が無い・関係が曖昧・XML が読めない場合は空。
- bookmark_names は全 story（本文・ヘッダ・フッタ・脚注・文末脚注・コメント）を走査し、`_GoBack` `_Toc…` と重複を
  そのまま返す（仕様どおり）。story part は open 時に parse 済みなので `story_root_node` の expect は既存の不変条件。
- 変異（手書き、`--test readers`）: landscape を None にする → `format_reads_every_field` が落ちる。
  bookmark を本文だけにする → `bookmark_names_cover_every_story_and_duplicates` が落ちる。
  numId の代わりに abstractNumId を返す → `numbering_ids_with_and_without_the_part` が落ちる。
  `w:cols` に `w:num` が無いときの既定を 2 にする → 落ちない（m2）。
- 他の open PR: #858（packages/docx、ADR-0038）とファイルの重なりは無い。

## Findings

### m1（Minor）: ADR-0038 の M1 note が古いまま
- 根拠: `docs/adr/0038-docxjs-compatible-api.md:675-682` は `numIds`・`page`・`bookmarks` を「empty for now, Open question」
  と書き、「no public read API」の Open question も残る。この PR は ADR-0011 にだけ note を足した（task の触ってよい
  ファイルに ADR-0038 が無いので作者の落ち度ではない）。
- 修正案: マージ後に ADR-0038 の該当箇所を「dg13 で埋まった（ADR-0011 note 参照）」に直す（#858 の ADR 変更と衝突しない形で）。

### m2（Minor）: ADR note に書いた「`w:cols` に `w:num` が無ければ 1 列」にテストが無い
- 根拠: 既定を 2 にする変異で `readers` が全部通る。Word が実際に書く `<w:cols w:space="720"/>` はこの経路を通る
  （fixture の大半）。
- 修正案: `format_of(r#"<w:cols w:space="720"/>"#).columns` が `count: 1, equal_width: true, widths: []` になる assert を足す。

### n1（nit）: `format()` の結果を `format_section` に戻すと `w:cols` に `w:num="1"` `w:equalWidth="1"` が足される
- 根拠: sdk-coverpage1.docx で `<w:cols w:space="425"/>` → `<w:cols w:num="1" w:space="425" w:equalWidth="1"/>`。
  意味は同じで、`columns` を `Keep` にするとバイト不変。writer 側の既存の挙動で、この PR の範囲外。
- 修正案: なし（往復でバイト不変が要る用途が出たら writer で既存値との比較を入れる）。

### n2（nit）: inspect の値が plan の範囲外になりうる（du13 向けの注意）
- 根拠: reader は `u32` の全域を返すが、plan の `PageDim`/`Twips` は 1..31680 など。ADR-0038 §1 の規則 3（追加する節は
  base の最後の節の値を引き継ぐ）で inspect の値をそのまま plan に入れると、`w:w="0"` などの base で build が拒む。
  `equalWidth` 省略で `w:col` を持つ `w:cols` も、読んだ値を `format_section` が `InvalidValue` で拒む。
- 修正案: du13 の仕様で「inspect の値を plan に入れる前に範囲を検査するか、引き継がずに省略する」と決める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
