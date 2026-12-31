# PR #936 レビュー（Opus, round 1）

対象: core/docx-batch-numbering @ acd4c700551425339846194c9dab2d4c6816fab9

## 結論（先に）
通常の本文末尾では、バッチの出力は 1 段落ずつの経路（append + style + format + runs + `apply_list`）とバイト単位で一致した。
再インデックスも 1 回だけで、numId・level・numbering part の拒否は item index と `BatchStep::List` を正しく返し、拒否時の出力も無変更だった。
ただし 2 件の Major がある。本文末尾で revision range が閉じていないと、`apply_list` は拒否するのにバッチは `Ok` で `numPr` を書く。
もう 1 件は、同じ `NewParagraph` を受け取るほかの公開 API 3 つが `list` を黙って捨てる。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: 閉じていない revision range の中では `apply_list` が拒否するのに、バッチは `Ok` で `numPr` を書く
- 根拠: 本文 `<w:p/><w:customXmlInsRangeStart w:id="9"/>`（`moveToRangeStart` と `moveFromRangeStart` も同じ）に
  `NewParagraph { list: Some((num, 0)), .. }` を足した。1 段落ずつの経路は `apply_list` の
  `check_list_target` → `check_structure_neighbour` → `check_paragraph_mark(structural)` が
  `info.in_revision_range` を見て `Err(InsideRevision { context: Direct })` を返す。
  バッチは `Ok(1)` を返し、`<w:p><w:pPr><w:numPr>…</w:numPr></w:pPr></w:p>` を range の中に書く。
  `list` の無い段落はどちらの経路も `Ok` なので、この差は今回の変更で入ったもの。
  `check_batch_list` は段落に依らない検査（gate、level、part、instance）しか持たず、新しい段落が置かれる位置の
  検査（`check_paragraph_mark` の structural 部分）が抜けている。ADR-0011 の note にある拒否の一覧にも `InsideRevision` が無い。
- 修正案: 書き込み前に、本文末尾の revision range が閉じているかを 1 回調べる（既存の `index` に
  「末尾で開いている range」を持たせるか、最後の子まで walk した状態を使う）。開いていれば、list を持つ最初の item で
  `fail(i, BatchStep::List, InsideRevision { context: Direct })` を返す。上の 3 種の range で、
  1 段落ずつの経路と同じ `Err` になり、出力が無変更であることをテストする。note にも追記する。

### M2（Major）: `NewParagraph` を受け取るほかの公開 API 3 つが `list` を黙って捨てて `Ok` を返す
- 根拠: `insert_paragraph_with(Place::After(p(0)), &NewParagraph { list: Some((num, 1)), runs: [..], .. })`
  は `Ok` を返すが、`numPr` は書かれない（本文は `<w:p><w:r><w:t>y</w:t></w:r></w:p>`）。
  `add_footnote_blocks` も `Ok(NoteId(1))` を返し、footnotes.xml に `numPr` が無い。
  `add_endnote_blocks` も同じ `NoteInput::Blocks` を通る。フィールドの doc コメントは「`apply_list` と同じように書く」と言っているので、
  呼び出し側は番号付きになったと思い込む（`Ok` での黙った誤り）。
- 修正案: 最小の対処は、この 3 つの API で `list.is_some()` を書き込み前に拒否すること
  （`Error::InvalidValue { what: "list", .. }` など。拒否時の出力が無変更であることのテストを付ける）。
  `insert_paragraph_with` で書けるようにするのでもよい。どちらにしても、`list` を見るのは `append_paragraphs_at` だけで、
  ほかでは拒否することを doc コメントと note に書く。

### m1（Minor）: 番号付き段落の item ごとに relationships part を読み直している（線形ではあるが重い）
- 根拠: `check_batch_list` は item ごとに `numbering_part()`（`pkg.relationships()` から `read_part` と `Relationships::parse`）を呼ぶ。
  release ビルドで 3000 段落を足すと、`list` 付きが 54 ms、無しが 12 ms だった。rels の多い文書では N×R に比例する。
- 修正案: numbering part 名も `known_num` と同じく、バッチの中で 1 回だけ求めてキャッシュする。

### m2（Minor）: open PR #931 が、`list` を書かない `NewParagraph { style, format, runs }` リテラルを追加している
- 根拠: `gh pr diff 931` の `crates/ooxml-docx-wasm/src/plan.rs` にある `docx::NewParagraph { style: …, format: …, runs: Vec::new() }`。
  #936 がマージされると、テキストの衝突が無くても #931 はコンパイルできなくなる。#913 と #911 も wasm の
  `plan.rs` と `doc.rs` に触れている（`BatchStep` の網羅 match）。
- 修正案: #936 のマージ後に、#931・#913・#911 の main 取り込みで `list: None` を足すことを、各タスク仕様に書く。

## 確認したこと（問題なし）
- style（`numPr` を持つ段落スタイル）、11 種の pPr 書式、rich runs、list を全部持つ item を、2 つの numId と 2 つの level を混ぜて足した。
  1 段落ずつの経路と出力がバイト単位で一致した。pPr の子の順序も同じ（`numPr` はスキーマの順で入る）。
- numId 0、level 9、存在しない numId、numbering part が無い場合: 両経路のエラーが同じで、バッチの出力は無変更。
- `mc:AlternateContent` を持つ本文（`UnresolvedSibling`）では、両経路とも拒否して出力が一致した。
  本文末尾の section break では、バッチは Append の段階で `SectionBreakAtEnd` を返す（list と無関係に以前からある差）。
- Structure gate は list を持つ item だけが見る。`apply_list` が最初に見る gate と同じ。
- 入れ子の深さの検査を省いた件: 深さの上限を下げられるのは cfg(test) で `pkg` を差し替える経路だけで、
  `Document` の公開コンストラクタには `ParseOptions` を渡す口が無い。本文の段落は path の長さが 2 なので、
  2 + 4 は既定の上限を超えない。省いてよい。
- 再インデックスの回数を数えるテスト: `reindex` と `reindex_counted` の両方がカウンタを増やす。
  バッチを item ごとの `apply_list` に戻すと N 回になって落ちるので、テストとして効いている。
- `NewParagraph` リテラルを書いている箇所（workspace 全体）は、`..Default::default()` を使うか `list: None` を足してあり、コンパイルできる。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）
