# PR #940 レビュー（Opus, round 3）

対象: loop-du7 @ f95559a1fc5d71a97953777fc7d9fe6a68e164cf

## 結論（先に）

round 2 の M1・m1・m2・m3 は、すべて挙動で解消を確かめた。200,000 段落の本文は `new Document` から `Packer.toBuffer` まで通る。
新しい Blocker と Major は無い。
表を含む本文の書き込みが段落数の 2 乗の時間になることを、新たに Minor（m1）として挙げる。
壊れたファイルは出ない。ただし ADR の「Linear build (#859)」に例外として記録されていない。
converged: yes。

## 前ラウンドの解消状況

- M1（大きな本文の `RangeError`）: **解消**。`resolveLists` は index ごとに代入する。
  - 200,000 段落: `new Document` と `Packer.toBuffer` が通る（52,351 B）。
  - 500,000 段落: `toPlan` が `INVALID_VALUE`（16,777,260 バイト > 16 MiB）を返す。
    main でも Rust の `plan.rs` が 16 MiB を超える plan を拒否するので、拒否する層が JS に変わっただけ。後退ではない。
  - splice に戻す変異を入れると、`du7 M1` のテストが落ちる。
- m1（末尾の空段落が既知の差に無い）: **解消**。owner 決定 2027-01-01 のとおり、次の 3 か所に記録された。
  - `known-differences.json` の `TRAILING_EMPTY_PARAGRAPH` の項目
  - ADR note の「(§4)」を G3 の規則に直した箇所と、Known differences の一覧
  - du7.md
- m2（参照名の長さによるサイズ見積もりの過剰拒否）: **解消**。`countBreaks` は `list` を数えない。
  - 200,000 文字の reference を持つ表を 200 個並べた本文が書ける。
  - `list` を数える形に戻す変異を入れると、`du7 m2` のテストが落ちる。
  - 下限の見積もりなので、数えないのは安全側。
- m3（セル内のエラーの path）: **解消**。入れ子でも利用者の index を指す。
  - プローブ: 外側と内側の両方の表で、1 行目に rowSpan 2 のセルを置く。内側の表の 2 行目のセルに、未定義の reference を付ける。
    path は `…rows[1].children[0].children[0].rows[1].children[0].children[0].numbering.reference` になった。
  - continuation セルは `userCell` に無く、物理 index に戻る。continuation の段落は `jc` だけで `list` を持たないので、エラーの出どころにならない。
  - `userCell.set` を消す変異を入れると、`du7 m3` のテストが落ちる。

## 確認したこと（問題なし）

- 手元のテスト（f95559a1）
  - `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2`: 530 件通過、失敗 0
  - `bash packages/docx/build.sh` の後の `node --test packages/docx/test/*.test.mjs`: 85/85
- main との関係
  - main は round 2 から進んでいない（d1da5adb）。`git merge-tree` は衝突なし。
  - #941（du8）は未マージ。表の中の画像（`write_tree` への `media`、`check_images` の表の走査）の統合は、round 2 のとおり後からマージされる側の仕事として残る。

## Findings

### m1（Minor）: 表を含む本文の書き込みが段落数の 2 乗の時間になり、ADR に記録されていない

- 根拠: `write_tree`/`write_nodes`（`doc.rs:622-`）は、ブロックごとに `insert_paragraph_with` か `append_paragraph` を呼ぶ。どちらも 1 回ごとに story を索引し直す（`document.rs:720` の `body::index`）。
  表の無い本文は #859 の `append_paragraphs_at` の一括で線形に書く。表が 1 つでもあると、本文全体がこの経路に入る。
  次の時間は、release の wasm で `Packer.toBuffer` だけを測ったもの。
  | 本文 | 時間 |
  | --- | --- |
  | 段落 4,000、表なし | 85 ms |
  | 段落 4,000 と 1 セルの表 1 つ（表は先頭でも末尾でも同じ） | 9.0 s |
  | 段落 8,000 と 1 セルの表 1 つ | 36 s |
  | 250 行 × 4 列の表だけ | 0.7 s |
  | 500 行 × 4 列の表だけ | 2.7 s |
  | 1,000 行 × 4 列の表だけ | 11 s |

  出力は正しく、壊れたファイルは出ない。main でも、リンクのある本文や `can_append_paragraphs` が偽の base は 1 段落ずつ書く経路に入り、同じく 2 乗になる。
  ただし ADR の「Linear build (#859)」は、2 乗になる経路を例外として列挙している。表を含む本文はこの列挙に無く、du7 の ADR note にも書かれていない。
- 修正案: この PR では、ADR note に「表を含む本文は 1 ブロックずつ書くので 2 乗（4,000 段落と表 1 つで約 9 s）」と記録する。
  線形にする作業は follow-up の Issue にする。案は、story の索引を差分で更新すること、または最上位の連続する段落を一括で書くこと。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
