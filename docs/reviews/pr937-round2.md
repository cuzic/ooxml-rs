# PR #937 レビュー（Opus, round 2）

対象: loop-du9 @ 99ed24769efc9301df811ad1ffd3ee1449d45d35

## 結論（先に）
main の取り込みと統合はうまくいっている。単一節の文書は main と 1 バイトも変わらない。複数の節の書き込み経路でも、
numbering、TOC、節をまたぐリンク、表、画像、page field が、正しい節に入ることを確かめた。batch と 1 件ずつの経路も同じバイトを書く。
ただし、ヘッダー/フッターに段落の文字と page field しか書けない。表と画像は、du9 のタスク仕様（「中身は段落と表（du7 があれば）」）と
ADR-0038（G3/G8、du8 の note「headers/footers … wait for those containers' units」）が du9 に割り当てたものなので、
既知の差として黙って範囲から外してよいものではない。ooxml-docx はどちらも story に書けるので、足りないのは wasm 側のつなぎだけ。
**converged: no**（M1）。

## 前ラウンドの解消状況
- M1（main との統合）: 解消。
  - `git show --remerge-diff 78912445` と `git diff origin/main HEAD` の削除行を読んだ。消えたのは置き換えた行だけで、
    du4–du8、du10、du12、dg14、dg15 の挙動は落ちていない。
    例えば `Prepare` は 5 要素になり、`set_lists` は節をまたぐようになった。`Later` と `apply_later` は `Written` に入った。
    `prepare` は全節の block を 1 つの body にする。
  - 1（field の統一）: `Inline::Field` は 1 つになり、page 系は `Item::Page` になった。pageRef/seq の経路はそのまま。
  - 2: `Settings` は `updateFields` と `evenAndOddHeaders` を持つ 1 つの型。どちらも編集の前に書く。
  - 3: `pageNumbers.fmt` は `LevelFormat`。JS の `NumberFormat` の 63 個の値は upstream `src/file/shared/number-format.ts` と同じで、LevelFormat とも一致する。
  - 4〜6: 下の「壊しにいった結果」を参照。
- m1: 解消。JS から 4 件（不等幅で children 無し、count 3 に幅 2 本、count 0、start -1）を試した。どれも構築時に `UNSUPPORTED_OPTION` で拒否され、パスはそのオプションを指した。
- m2: 解消。`known-differences.json` と ADR note に (a)(b) がある。
- m3: 解消。`numPages` と `sectionPages` の写像を入れ替える変異で、`page_fields_keep_their_instructions_in_order` と `page_fields_in_table_cells_follow_their_paragraph` が落ちた。
- m4: 解消。`null`、`0`、`1`、`'yes'` を渡すとどれも通り、`1` と `'yes'` のときだけ settings が変わった。
- n1: 解消。d.ts のキーはリテラルになった。

## 確かめたこと（問題なし）
- **単一節は main とバイト同一**: main（67ba3c35）の wasm と PR の wasm で、次の 7 文書の出力を比べた（時刻は固定）。
  sha256 がすべて一致した。
  - 段落と見出し
  - 節の設定（横向き、余白、continuous、titlePage）
  - 空の節
  - 表
  - 画像
  - list + TOC + updateFields
  - bookmark、外部リンク、内部リンク、pageRef、seq
- **upstream 9.21.0 との XML 照合**:
  - page field は begin / instrText / separate / end の run に分かれ、各 run に TextRun の rPr が付く。
    例えば `bold` の `Page {PAGE} of {NUMPAGES}` で確かめた。
  - `evenAndOddHeaderAndFooters: true` は `<w:evenAndOddHeaders/>` を書く。
  - `pageNumbers` は `<w:pgNumType w:start="3" w:fmt="upperRoman"/>` を書く。
  - round 1 で upstream と突き合わせた形から変わっていない。
- **複数の節を壊しにいった結果**（一時的な Rust プローブで試した。コミットしていない。本文の骨格は段落、sectPr、表、SDT の順で確かめた）:
  - list、TOC、節をまたぐ内部リンク（bookmark は節 0、リンクは節 3）、空の中間節、TOC だけの最後の節:
    各 sectPr が正しい段落に入る。numPr は節 0 と節 1 の両方に付く。
  - 表と画像を節 1 以降に置いた場合。表で終わる節、TOC で終わる節、空の節:
    表や TOC の後に sectPr 用の空段落が入る。空の節は sectPr だけの段落になる。
  - 表のセルに page field を置いた後で、本文にも page field を置いた場合（2 節、セルに 2 つ、本文に 3 つ）:
    5 つの field がすべて正しい段落に入る。`Written::shift` から page の行を外す変異は、`page_fields_in_table_cells_follow_their_paragraph` で落ちる。
  - 読み込んだ base（段落、表、段落）に 2 節を足す場合。足す節の先頭が表の場合と、batch の場合も試した:
    `start + offset` で計算した節の終わりは、足した側の正しい段落を指す。
  - batch と 1 件ずつの経路: 上の 11 通りの plan で、どれもバイトが同じ。
  - `format_section` を節 0 だけにする変異は、`every_block_works_in_a_later_section` で落ちる（round 1 では生き残った変異）。
- ヘッダーの段落で、run、tab、page field、改行、run をこの順に並べても、順序どおりに書かれる。
  sectionPages に `rPr` を付けても書ける。

## 検証（手元）
- `cargo test -p ooxml-docx-wasm --all-features -- --test-threads=2`: 15 + 57 passed。
- `cargo clippy -p ooxml-docx-wasm --all-targets --all-features -- -D warnings`: 警告なし。
- `bash packages/docx/build.sh`（PR と main の両方）。
- `node --test packages/docx/test/*.test.mjs`: 109 passed、skip 0（python-docx の e2e も実際に走った）。
- 手書きの変異: 上の 3 つはすべてテストで落ちた。
- CI（99ed2476）: Rust、DOCX package、libreoffice が緑。

## Findings

### M1（Major）: ヘッダー/フッターで表と画像を拒否する。タスク仕様と ADR-0038 が du9 に割り当てた範囲で、ooxml-docx は書けるのに wasm 側のつなぎが無い
- 根拠:
  - `docs/tasks/du9.md` のスコープには「`headers`/`footers` … 中身は段落と表（du7 があれば）」とある。du7 は main に入っている。
  - ADR-0038 の G3 は「tables inside cells, headers/footers and notes; first content of an empty container (new header part)」を含む。
    G8 も「images in table cells, headers/footers and notes (with their own part relationships)」を含む。
  - du8 の note（1082 行）は「headers/footers and footnotes wait for those containers' units」として、ヘッダーの画像をこの unit に送っている。
    この PR がこれらを既知の差にすると、担当する unit が無くなる。こうした範囲の変更は実装側で決めず、Open questions に上げるものである。
  - upstream では `Header.children` が `(Paragraph | Table)[]`（`header.ts:22`）。demo にも `images/images-in-header-and-footer.ts`、
    `images/image-in-header-table-cell.ts`、`layout/sections-headers-and-footers.ts`（表）がある。会社ロゴの画像や、
    フッターで page number をレイアウトする表は、ふつうの使い方である。
  - JS で試した結果: ヘッダーの `ImageRun`、フッターの `Table`（セルに `PageNumber.CURRENT`）、ヘッダーの `ExternalHyperlink` は、
    どれも構築時に `UNSUPPORTED_OPTION children[0]` で拒否される。
  - ooxml-docx はどれも story に書ける:
    - `insert_table` は story を問わない。body の外で最後に入れた表の後には空段落を足す（`tables.rs:1764`、テスト `tables.rs:762`）。
    - `insert_image_with` は story の part に関係を作る（テスト `images.rs:99-105`）。
    - `insert_hyperlink` も story の part に関係を作る。
- 修正の大きさ（小〜中、wasm と JS だけ）:
  - `stories()` で段落を run に展開している処理をやめ、本文と同じ `nodes(&story.blocks, root, base, names, top=false)` を使う。
  - `finish_sections` で、`add_header`/`add_footer` が作った段落 0 を anchor にして `write_nodes(doc, &nodes, Some(ParaRef::new(id, 0)), false, …)` を呼ぶ。
    セルの最初の段落と同じ扱い。
  - `Written` は story ごとに新しく作り、その story の `write_pages` と `apply_later` をその場で済ませる。
    `Written::shift` は story を見ずに index だけで比べるので、本文と共有すると本文の参照がずれる。
  - TOC（top=false で既に拒否される）と list は、拒否のままでよい。
  - JS 側:
    - `paragraphs()` の plain の判定を、paragraph と table を受ける判定に替える。
    - `mediaOf` と `resolveBlocks` を headers/footers の blocks にも通す。
  - テスト:
    - ヘッダーの画像が header part の rels で解決すること。
    - フッターの表のセルに page field があること。
    - 外部リンクの関係が header part にあること。
    - e2e を 1 件。
  - 画像と表だけ先に入れ、リンクは拒否のまま既知の差に残してもよい。その場合は ADR note の既知の差から表と画像を消し、残る理由を書く。
  - 範囲を外すなら、owner の判断を受けて ADR と du8 の note を書き換え、担当する unit（Issue）を決めること。どちらにするかは owner が決める。

### m1（Minor）: TOC のすぐ前後の段落に page field があると `InsideField` で拒否する。単一節でも起きるが、テストと既知の差に無い
- 根拠: 一時プローブで試した。
  - `[toc, p("a ", page)]` は `InsideField /sections/0/blocks/0` になる。
  - `[p("a ", page), toc]` は `InsideField …/blocks/1` になる。
  - 間に段落を 1 つ挟むと通る。
  - 原因: TOC は field を書いた後で入り、`insert_table_of_contents` が field を持つ隣の段落を拒否する。
  - seq では main でも同じ拒否になるので、新しい制約ではない。ただし page field は du9 で契約内になったので、この PR で範囲が広がった。
    例えば、本文の「TOC の直後に Page N」という形が拒否される。出力は無く、安全側の拒否である。
- 修正案: 既知の差（ADR note と `known-differences.json`）に載せ、拒否テストを 1 件付ける。
  または、TOC を field より先に入れ、SDT の段落数ぶん `pages` と `later` をずらす。

### m2（Minor）: page field と同じ段落で、画像と bookmark まで拒否するのは広すぎる（M1 を直すと目に付く）
- 根拠:
  - `plan.rs` の `new_paragraph` は、page field と run 以外の inline が同じ段落にあると拒否する。
    理由は「anchor を run の番号で探すので、各 inline が 1 run である間だけ成り立つ」こと。
  - しかし `apply_items` で、画像はその場で 1 run として入る。bookmark は run を増やさない。
    run の番号がずれるのは、後回しにされる link、pageRef、seq（`later`）だけである。
  - M1 でヘッダーに画像を入れると、「ロゴ、タブ、Page N」を 1 段落に書く形（ヘッダーでよく使う）がここで拒否される。
- 修正案: `apply_items` の run の数え方に、画像（1 run）と bookmark（0 run）を入れる。
  拒否するのは `later` に回る inline だけにし、既知の差の文を狭める。

### n1（nit）: JS の page field の拒否のパスが `children` で、index が付かない
- 根拠: link を含む段落に page field を置くと、`UNSUPPORTED_OPTION` のパスが `children` になる。
  ほかの拒否は `children[i]` まで指す。
- 修正案: 最初の page field の index をパスに含める。

## 他の PR との干渉
- main（67ba3c35）に対する `git merge-tree`: 衝突なし。PR は main を取り込み済み。
- #938（loop-du11、脚注）: この PR と次の 14 ファイルで衝突する。plan.schema.json、doc.rs、plan.rs、tests/plan.rs、ADR-0038、
  docxjs-option-contracts.mjs、docxjs.d.ts、contract.mjs、index.mjs、normalize.mjs、docxjs-e2e.test.mjs、docxjs-model.test.mjs、
  docxjs-readback.py、imports.mts。
  - du11 は今の main とも同じ 14 ファイルで衝突するので、du9 を先に入れても衝突するファイルは増えない。
  - 統合の要点: 脚注も story である。du11 が脚注の中身をどう書くかを、M1 の修正（story に `nodes`/`write_nodes` を使う）とそろえる。
    `Written` を story ごとに分けることも同じ。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
