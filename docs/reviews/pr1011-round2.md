# PR #1011 レビュー（Opus, round 2）

対象: fix/docxjs-959-note-bookmarks @ 7ad630b9508004e65599486e156ca56c9b592f7e

## 結論（先に）
round 1 の M1・M2・m1・n1 は挙動で解消を確認した。body から note への link が無いプランは、main と出力が一致する（下記の件数）。
ただし、順序を切り替える条件は body の `What::Link` しか見ていない。このため、body の PAGEREF だけが note の
bookmark を指すプランは `UnknownBookmark` で拒否される。round 1 の head では、note を常に先に書いていたのでこのプランも解決していた。
ADR の追記は「body の link または PAGEREF が note の bookmark へ解決する」と書いている（M1）。converged: no。

## 前ラウンドの解消状況
- M1（cross でないプランのバイト）: 解消。round 1 と同じく、main（origin/main 8d9d8943）と PR の `build_with` に
  入出力のハッシュ記録を入れ、ooxml-docx-wasm の全テストとプローブ 2,520 プランを両方で回した。
  プローブは body 12 種 × footnote 6 種 × endnote 5 種 × base 7 種（blank と reference/fixtures/docx の HelloO14、ftEdNote、
  TOC2、table-alignment、Headers、Field-more-field）。body は link・PAGEREF・fromHeadings の TOC・table・外部リンク・PAGE を含む。
  note は bookmark・note 間と body への link・PAGEREF・list を含む。
  - プローブ: body→note の link が無い 1,638 プランはすべて main と同じ結果（バイトまたは拒否の code と path）。
    差は 165 プランで、どれも body に note の bookmark を指す link がある（main では body の link で `UnknownBookmark`）。
  - 全テストを含む `build_with` の呼び出し 3,558 件（main と PR の共通のもの）では、差が 167 件。165 件は上と同じ、
    残り 2 件は n1 で意図した拒否の path の変化（`BookmarkExists` が body から note のコピーへ移る）。
  - fromHeadings の TOC と note の bookmark があるプランでも、`_Toc` の id は main と同じ順。変異 D（cross でない分岐で、
    note を TOC より先に書く）は `toc_ids_come_before_note_bookmark_ids` で落ちる。
- M2（table 経路の note の deferred 項目）: 解消。変異 A（`write_tree` から `resolve_later` に空の `noted` を渡す）と
  変異 B（cross 分岐で `write_notes` の項目を捨てる）は、どちらも `links_cross_body_and_notes_with_a_table` で落ちる。
  変異 C（cross でない分岐で note の項目を捨てる）は、`links_cross_body_and_notes` と `a_note_keeps_its_hyperlink_field_and_bookmark` で落ちる。
- m1: 解消。ADR に「body の拒否は note の拒否より先」と、複数ある場合の優先は未規定であることが書かれた。
- n1: 解消。`write_notes` の doc コメントが実際の順序と合っている。

## Findings

### M1（Major）: body の PAGEREF だけが note の bookmark を指すと、`UnknownBookmark` で拒否される
- 根拠: `resolve_later`（crates/ooxml-docx-wasm/src/doc.rs の `let cross = …`）は、`What::Link { target: Bookmark(n) }` だけを見る。
  `What::Field(FieldSpec::PageRef { bookmark, .. })` は見ない。PAGEREF を入れる `insert_field` は、その時点で
  bookmark が無ければ `UnknownBookmark` を返す（crates/ooxml-docx/src/insert_field.rs:453）。
  body に link が無いと、note を書く前に body の PAGEREF を入れることになる。
  プローブ: body が `[run, pageRef("nf")]`、footnote が `bookmark "nf"` のプランは、7 つの base すべてで
  `UnknownBookmark /sections/0/blocks/1/inlines/1` になる。PAGEREF が table のセルにある場合、TOC と並んで endnote の bookmark を指す場合も
  同じ結果で、合わせて 90 プランが拒否される（main と同じ結果なので、上の「差」には出ない）。
  docx.js では `new PageReference('inNote')` を body に置き、同じ plan に `InternalHyperlink` が無い場合に当たる。
  テストで通らないのは、`links_cross_body_and_notes`、table 版、e2e のどれも、PAGEREF と同じ plan に body→note の link を入れているから。
  ADR-0038 の追記（「a body link or PAGEREF to a bookmark in a note … resolve」）とも食い違う。
- 修正案: `cross` の判定に `What::Field(docx::FieldSpec::PageRef { bookmark, .. })` を加える（名前の比較は link と同じ小文字化）。
  body の PAGEREF だけで note を指すケースを、flat 経路と table 経路に 1 つずつ足す。

## その他の確認
- 順序を切り替える条件: body（セルを含む）の deferred link の名前が、その時点の `doc.bookmark_names()`（base を含む全 story）に無いこと。
  TOC のハイパーリンクは body の `_Toc` を指し、deferred 項目ではないので関係しない。header に link を置く plan は、main と同じく
  `UnsupportedInUnit /sections/0/headers/default/blocks/0/inlines/1` で拒否される。base の note にある bookmark への body link は、
  名前が既にあるので cross にならず、main と同じ順序になる。名前がどこにも無い body link は cross 側に入るが、結果は `Err` だけになる。
- note→body だけのプラン（body に bookmark、note から link/PAGEREF）: main の順序のまま解決し、バイトも main と一致する
  （例: body=bodylinks/toc/table × footnote=bm_link_bb/ext_pr_bb × endnote=pr_bb は、blank base で全部 `Ok`）。
- Err ⇒ byte-identical: build はメモリ上で行い、`Err` ならバイトを返さない。`tests/plan.rs` の `refused` は base が変わらないことも確かめている。
- 他の open PR で `crates/ooxml-docx-wasm/src/doc.rs` や ADR-0038 に触るものは無い（#1002 はマージ済み）。main（8d9d8943）とは
  `git merge-tree` で衝突しない。main 側の docx の変更は `insert_field.rs` の #980 だけで、このプローブの結果には影響しない。
- 手元: `cargo test -p ooxml-docx-wasm --all-features` は通る。Node の `packages/docx/test/*.test.mjs` と `docxjs/*.test.mjs` は 163/163 が通る。
- CI（7ad630b9）: Rust（test、clippy、codegen）、DOCX package（Node 26）、docx-JS harness、libreoffice がすべて pass。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
