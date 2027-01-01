# PR #937 レビュー（Opus, round 3）

対象: loop-du9 @ cde8fe940582ee675bb5cffaf52721161235434b

## 結論（先に）
round 2 の M1、m1、m2、n1 はすべて挙動で解消を確かめた。ヘッダー/フッターの表と画像は、本文と同じ `nodes`/`write_nodes` で
story の段落 0 から書かれ、`Written` は story ごとに作られる。画像の関係は各 header/footer part の rels に入る。
複数画像、本文と共有する画像、入れ子の表、first/even、画像入りヘッダーを持つ base、3 節、batch と 1 件ずつの比較を試し、
rels の重複、ぶら下がり参照、docPr id の重複は見つからなかった。新しい Blocker/Major は無い。**converged: yes**（nit 1）。

## 前ラウンドの解消状況
- M1（ヘッダー/フッターで表と画像を拒否）: 解消。
  - JS の `storyBlocks` は段落と表を受け、セルにも同じ規則を当てる。`mediaOf`/`toMedia` は本文と story の両方の block を見る。
  - Rust の `check_story` は list、TOC、link、bookmark、pageRef/seq を、表のセルの中まで拒否する。
  - ADR note と `known-differences.json` は「段落と表、画像と page field まで」に書き換わった。
- m1（TOC の隣の page field）: 解消。既知の差に載り、拒否テスト `a_page_field_next_to_a_toc_is_refused` がある（前後の両方と、間に段落を挟めば通ること）。
- m2（page field と画像・bookmark の同居）: 解消。`apply_items` は画像を 1 run として数える。bookmark の marker は run を増やさない。
  拒否は link、pageRef、seq だけになった。anchor の位置は下の「壊しにいった結果」で確かめた。
- n1: 解消。link と同じ段落の page field は `children[i]` を指す（model テスト）。

## 壊しにいった結果（一時プローブ。コミットしていない）
`doc.rs` のテストモジュールに一時的なプローブを入れた。各 plan は `build_with(…, true)` と `build_with(…, false)` でバイト一致を確かめ、同じ plan の 2 回の build でも一致を確かめた。
検査は次のとおり（全 part）:
- 各 part の rels で Id と Target が重複しない。
- 外部以外の Target は package にある。
- `r:embed` と header/footerReference の `r:id` は、その part 自身の rels で解決する。
- header/footer の part には Content_Types の Override がある。
- `wp:docPr/@id` は文書全体で一意である。

- **1 つのヘッダーに画像 3 つ**（PNG, GIF, PNG）、その間に run と page field がある場合。first ヘッダーに GIF、even ヘッダーに入れ子の表
  （外の表のセルに段落と内の表、内のセルに画像、run、NUMPAGES）、even フッターに画像、本文にも PNG:
  - media part は 2 つ（PNG と GIF を 1 つずつ）。
  - header.xml の rels は 2 本で、同じ PNG の 2 つの画像は同じ rId を共有する。
  - header1、header2、footer、document の rels は 1 本ずつ。
  - docPr id は 1〜7 で一意。
  - 内の表の後と外の表の後に空段落が入る（セルと story の終わりは段落。ooxml-docx の `insert_table` の既定の挙動）。
- **本文は段落だけ（batch の経路）で、ヘッダーに画像 2 つ**: batch と 1 件ずつの経路でバイトが一致した。
- **3 節で、各節にヘッダー（画像、run、表のセルに page field）とフッター（セルに画像、段落）がある場合**:
  - 各 sectPr の header/footerReference は、それぞれの節の `H{i}`/`F{i}` を持つ part を指す。
  - 各節の表は、その節の sectPr より前にある。
  - header と footer の part は 3 つずつあり、media は 2 つ。
- **画像入りヘッダー（default、PNG と GIF）を持つ base**:
  - first ヘッダーを足す。中身は画像 2 つと、表のセルに GIF:
    - header1.xml の rels は 2 本（同じ GIF は 1 本にまとまる）。
    - 本文に足した画像は、base の `rId8`（image1.png）を使い回す。
    - docPr id は base の 1〜3 の続き（4〜）。
  - 後ろのフッターで失敗する場合（`NoSuchStyle`）: `UnknownStyle /sections/0/footers/default/blocks/0/style` を返し、base のバイトは変わらない。
  - 下の「所見」も参照。
- **m2 の anchor の位置**: 書かれた順序を読んだ。
  - 本文 `[page, img A, bookmark(m), numPages, img B, "z", sectionPages]` の書かれた順序:
    ` PAGE `, `A`, `[ m ]`, ` NUMPAGES `, `B`, `z`, ` SECTIONPAGES `。
  - `[bookmark(q), page]` は `[ q ] PAGE` の順に書かれる。`[img, page]` は `C PAGE` の順に書かれる。
  - ヘッダー `[img, tab, "Page ", page, " of ", numPages, img]` の書かれた順序: `H TAB Page  PAGE  of  NUMPAGES  H2`。
- **JS で本文とヘッダーに同じ `ImageRun` を使う場合**:
  - `word/media/image1.png` は 1 つ。
  - document.xml.rels と header.xml.rels は、それぞれその画像への関係を 1 本ずつ持つ。
- **upstream 9.21.0 との構造の照合**:
  - upstream の `next-compiler.ts` は、header/footer ごとに `word/_rels/headerN.xml.rels` を作り、その part の画像の image 関係を入れる。media は `word/media/` で共有する。
  - この PR の出力も同じ形である（part 名の番号付けは違うが、既知の差ではない）。
- 手書きの変異:
  - `apply_items` の画像の `runs += 1` を消すと、`a_page_field_may_share_a_paragraph_with_an_image_or_bookmark` と `headers_and_footers_hold_images_and_tables` が落ちる。
  - `story_count` を `doc.paragraph_count()`（本文の数）に戻すと、`blocks_after_a_table_in_a_footer_keep_their_place` が落ちる。

## 所見（finding にしない）
- base に既に default ヘッダーがある場合、plan の default ヘッダーは新しい part（header1.xml）として作られ、sectPr はそれを指す。
  古い header.xml は document.xml.rels に残り、sectPr からは参照されない。ぶら下がりではなく、Word でも開ける。
  これは ooxml-docx の `add_header` の既存の挙動で、round 2 の段落だけのヘッダーでも同じなので、この PR の範囲外とする。
  base の扱いは du13（`Document.load`）で整理する。
- JS で `Bookmark` の中に `PageNumber` を置くと、構築時は通り、`Packer` で `UnsupportedInUnit …/inlines/0/inlines/1` として拒否される。
  「bookmark の中の field」は du10 の既知の差（ADR 894/906 行）で build 時の拒否として記録済みで、出力も無いので問題にしない。

## 検証（手元）
- `cargo test -p ooxml-docx-wasm --all-features -- --test-threads=2`: 15 + 62 passed（1 ignored）。
- `cargo clippy -p ooxml-docx-wasm --all-targets --all-features -- -D warnings`: 警告なし。
- `bash packages/docx/build.sh` の後の `node --test packages/docx/test/*.test.mjs`: 110 passed、skip 0（python-docx の e2e も走った）。
- `node packages/docx/scripts/gen-contracts.mjs --check`: 通過。
- tsc: `ci-node.sh` の 2 つの tsc 呼び出しを、手元にあった typescript 5.9.3 と @types/node 24.7.0 で実行した（CI は 22.20.8）。どちらもエラーなし。
  CI の `DOCX package tests (Node 26)`（tsc を含む）も緑。
- CI（cde8fe94）:
  - `test, clippy, codegen --check (Rust 1.99)`: 緑。
  - `DOCX package tests (Node 26)`: 緑。
  - `changes`: 緑。
  - `libreoffice`: このファイルを書いた時点で pending。

## Findings

### n1（nit）: `docxjs.d.ts` の Header/Footer のコメントが古い
- 根拠: `packages/docx/src/docxjs.d.ts:139` のコメントは「Paragraphs of text, tabs, breaks and page numbers: a list, link, bookmark, image, pageRef or seq is refused」のまま。
  型は `(Paragraph | Table)[]` になり、画像も受けるようになった。
- 修正案: 「Paragraphs and tables of text, tabs, breaks, images and page numbers: a list, TOC, link, bookmark, pageRef or seq is refused」にする。

## 他の PR との干渉
- main（37b29073）に対する `git merge-tree`: 衝突なし。
  - round 2 以降に main へ入ったのは #950（pptx）と #951（xlsx）で、docx のファイルには触れていない。
- #938（du11、脚注）との衝突の状況は round 2 と同じ。脚注の中身も、この PR の story の書き方（`nodes`/`write_nodes` と、story ごとの `Written`）にそろえるとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
