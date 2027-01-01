# PR #940 レビュー（Opus, round 2）

対象: loop-du7 @ 7bc3d10d66f87df84faa83030902a43634386305

## 結論（先に）

round 1 の M1・M2・m1・m2・m4・m5 は挙動で解消を確かめた。表のある本文を一つずつ書く新しい経路も、
入れ子、本文の先頭と末尾の表、連続する表、表をまたぐ参照、読み込んだ base、の各プローブで正しく書けた。
表の無い本文の出力も、main とバイト単位で一致した。
ただし `resolveLists` の書き換えで、段落だけの大きな文書が `RangeError` を投げるようになった。
main は 200,000 段落の文書を書けるが、この PR では `new Document` の時点で落ちる（M1）。
converged: no。

## 前ラウンドの解消状況

- M1（du6/du10/du12 の経路が表のある本文に届かない）: **解消**。
  - 次をプローブで確かめた。
    - セル内と表の後ろの段落の番号付け
    - 内部・外部ハイパーリンク、ブックマーク、PAGEREF
    - 3 段の入れ子の中から外の段落への参照と、その逆向きの参照
  - `write_nodes` の index の補正に手書きの変異を入れた。
    - 落ちた: `cells.iter().rev()` の除去、Later の shift の除去、TOC の shift の除去、
      表の挿入後の shift の除去、段落の挿入後の shift の除去
    - 生き残った: 末尾の TOC 用の段落の後の shift（l.712）。
      本文の最後なので後ろに index が無く、この shift は何もしない。等価な変異。
- M2（表の書式の写像にテストが無い）: **解消**。`table_formats_reach_the_xml` は `tblPr`・`trPr`・`tcPr` を完全な文字列で比べる。
  continuation セルの書式も、回数 2 で確かめている。
- m1（百分率の丸め）: **解消**。`33.33%` は `[3008, 6018]`、`0.009%` は `[1, 9999]` になる（モデルテスト）。
- m2（深い入れ子の `RangeError`）: **解消**。17 段目で `INVALID_VALUE`（`rows`）。
  16 段の中に bookmark・内部リンク・下線付きの run を入れても、Rust まで通って書ける。
- m3（表だけの本文の先頭の段落）: **先頭は解消**。`[table]` は `tbl, p, sectPr` で始まる。
  末尾の空段落は残っていて、upstream と違う（下の m1）。
- m4（グリッドとセル順のテスト）: **解消**。`cells_keep_their_own_content_in_order` は、`rev()` を外す変異で落ちる。
  `??=` を `=` にする変異には、モデルテスト m4 の `[100, 500]` が対応する。
- m5（負の indent が note に無い）: **解消**。ADR note に追記された。

## 確認したこと（問題なし）

- **取り込み**（`git show --remerge-diff` と main との差分）
  - main 側のテストで消えたものは無い。比べたのは `tests/plan.rs`・`doc.rs`・`docxjs-e2e`・`docxjs-model` のテスト名と `readback.py` のキー。
  - 消えた assert は、main の後続ユニット用プローブ `{"kind":"table"}` の 2 行だけ。
    表は実装されたので、プローブを `image` に移している。
  - du4/du5/du6/du10/du12/dg14/dg15 の経路（`fill`、`apply_list`、`apply_items`、`apply_later`、TOC の後置）は
    表の無い本文で main と同じ順に呼ばれる。
- **表の無い本文は main とバイト一致**。main（d1da5adb）と PR の wasm をそれぞれビルドし、
  `toPlan` → `build` の sha256 を比べた。12 件すべて一致した。
  - 本文: plain、lists、links（内部・外部・PAGEREF・SEQ）、tocs（先頭・連続・末尾）、TOC だけ、空
  - それぞれを blank と loaded base の両方で
- **新しい書き込み経路のプローブ**（`word/document.xml` を木として読んだ）
  - 入れ子 3 段: 各リンク・PAGEREF・番号付けは、頼んだ段落に付く。ブックマーク id に重複は無い。
  - 本文の先頭と末尾の表
  - 連続する 3 つの表
  - 表をまたぐ参照: 前方参照と後方参照のどちらも正しく付く。
  - TOC: 表の前・後ろ・末尾の 3 か所。見出しは、upstream の `BLOCK_CONTAINERS` と同じくセル内の見出しも含む。
  - loaded base: 末尾が空段落の base と、末尾が表の base。
    - 表から始める、段落と表、TOC つきの 3 通りを試した。
    - いずれも付け足した位置に正しく入った。
- **新しい拒否**
  - 表の直前の TOC（前に段落が無いもの）: upstream は受け付ける。
    ただし G3 では、表と表の間や本文の先頭に SDT を置く基準の段落が無い。
    G10 は書き終えた本文を走査するので、TOC は最後に入れるしかない。拒否は妥当で、ADR note に書いてある。
  - セル内の TOC: JS では `TableCell.children` が `UNSUPPORTED_OPTION` を返す
    （upstream の型も `Paragraph | Table` だけ）。Rust の拒否は、plan を直接書いたときだけの防御。妥当。
  - 入れ子の上限 16: upstream に上限は無い。
    serde_json の 128 段の範囲で、plan の外側 4 段と表 1 つあたり 6 段を使うと、約 20 段が限界になる。
    16 段目の中の段落に inline を入れても通るので、16 は余裕を見た値として妥当。
- CI（7bc3d10d）: すべて緑。手元のテスト:
  - `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`: 全件通過
  - `node --test test/*.test.mjs`: 82/82
  - `gen-contracts --check`: 通過

## Findings

### M1（Major）: 段落だけの大きな文書が `RangeError` を投げる（main からの後退）

- 根拠: `numbering.mjs:148` の `blocks.splice(0, blocks.length, ...visit(blocks, 'sections[0].children'))` が、
  本文の全ブロックを関数の引数に展開する。`resolveLists` は表の有無に関係なく、すべての `Document` で呼ばれる。
  同じ `Paragraph('x')` を N 回並べた本文で `new Document` を呼んだ結果は次のとおり。
  | N | main（d1da5adb） | PR |
  | --- | --- | --- |
  | 100,000 | ok | ok |
  | 200,000 | ok（`Packer.toBuffer` も 52 KB を書く） | `RangeError: Maximum call stack size exceeded` |
  | 500,000 | ok | `RangeError` |

  `DocxJSCompatError` ではない。また、表の無い本文は main と同じに動く、という取り込みの前提も崩れる。
- 修正案: 展開をやめ、`visit` の結果を index ごとに代入する（main と同じ、その場での書き換え）。
  200,000 段落の文書が作れることを確かめるモデルテストを 1 つ足す。

### m1（Minor）: 表で終わる本文の末尾の空段落は upstream と違うのに、既知の差として記録されていない

- 根拠: upstream の `Body.prepForXml`（`body.ts`）は、本文が 1 節なら `sectPr` を末尾に移すだけで、段落を足さない。
  表で終わるセルには `TableCell.prepForXml` が空段落を足すが、本文には足さない。このため次の差がある。
  - `[table]`: upstream は `tbl, sectPr`、PR は `tbl, p, sectPr`
  - `[paragraph, table]`: upstream は `p, tbl, sectPr`、PR は `p, tbl, p, sectPr`

  du7.md は「末尾の空段落は G3 の規則のまま」としているので、挙動は owner 決定のとおり。
  ただし記録に次の問題がある。
  - ADR note は「as upstream does … one trailing paragraph (§4)」と書いている。
    §4 は追加した節の区切りの規則で、最後の節には当てはまらない。
  - `known-differences.json` から du7 の項目を消し、「no difference left」としている。
    意味比較（ADR §「Semantic comparison」）では、python-docx の段落一覧に空段落が 1 つ増えるので、ここに載せるべき差が残っている。
  - m3 の依頼どおりの「upstream と同じ段落構造」は、末尾では満たせていない。
    満たすには、基準にした段落を消す API が要る（`delete_paragraph` は変更履歴つき）。
- 修正案: `known-differences.json` に「表で終わる本文の末尾の空段落」を理由つきで戻し、ADR note の「(§4)」を G3 の規則に直す。
  末尾も upstream に合わせるかは owner に確認する（新しい API が要る）。

### m2（Minor）: 表を含む本文では、番号付けの参照名の長さでサイズの下限を見積もり、黙って過剰に拒否する

- 根拠: `document()` は `copiesTables(blocks)` のとき、`resolveLists` の前に `countBreaks` を呼ぶ。
  この時点の段落レコードは `list: {reference}` を持っていて、参照名の長さを plan のバイト数として数える。
  plan では参照名は `numbering: {num, ilvl}` になり、名前の長さは残らない。
  200,000 文字の reference を使う番号付き段落を、本文に 200 回並べた場合と、その段落を入れた表を 200 回並べた場合を比べた。
  - 段落を並べた本文: 書ける（9.7 KB）
  - 表を並べた本文: `INVALID_VALUE` at `sections[0].children`

  安全側の拒否で、バイト列は出ない。
- 修正案: 見積もりで `list` を数えない（`numbering` の最小の長さに置き換える）。あるいは、表の中の `list` の見積もりを固定長にする。

### m3（Minor）: セル内の番号付けのエラーの path が、展開後のセル番号を指す

- 根拠: 1 行目に rowSpan 2 のセル、2 行目に子が 1 つのセルがある表を作る。
  2 行目のセルの段落に、未定義の reference を付ける。
  このとき path は `…rows[1].children[1].children[0].numbering.reference` になる。
  利用者の `TableRow` の子は 1 つなので、`children[0]` が正しい。
  番号の 1 は、rowSpan の展開で差し込まれた continuation セルの分。
- 修正案: path に物理セルの番号を使う。`table()` が展開の際に元の index を（plan に出さずに）持たせる。

### 他の open PR との干渉（#941 du8）

`git merge-tree origin/loop-du8 HEAD`（ed2f84f9）では、次の 6 ファイルが CONFLICT になる。

- `crates/ooxml-docx-wasm/plan.schema.json`
- `crates/ooxml-docx-wasm/src/plan.rs`
- `crates/ooxml-docx-wasm/tests/plan.rs`
- `docs/adr/0038-docxjs-compatible-api.md`
- `packages/docx/src/docxjs/index.mjs`
- `packages/docx/src/docxjs/normalize.mjs`

`doc.rs` は自動でマージされるが、意味の統合が要る。

- du8 の `check_images` は `prepared.paragraphs` しか走査しない。表のある本文では `paragraphs` は空なので、セル内の画像の検査が抜ける。
- du8 は `append_one_by_one` にだけ `media` を渡す。`write_tree` の経路には画像が届かない。

後からマージされる側は、`Node` を走査して画像を検査し、`write_nodes` に `media` を渡す必要がある。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
