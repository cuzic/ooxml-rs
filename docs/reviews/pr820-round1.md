# PR #820 レビュー（Opus, round 1）

対象: loop-dg10b @ 521044ea4c3ecfb3a1d88c6d09273756fe0b9998

## 結論（先に）
`TocContent::FromHeadings` は docx 9.21.0 の `heading-entries.ts` を忠実に移している（`levelIn`・`headingLevelOf`・
`styleOutlineLevelOf`・`textOf`・`titleRunsOf`・`contentOf`・`bookmark()` を行ごとに照合）。Err ⇒ byte-identical、局所性、
`_Toc` の名前と id の一意性は、プローブでも崩せなかった。残りは section 幅の読み方の穴と、テスト・PR 本文の不足だけ。
converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと（プローブ。コミットしていない）
- 局所性: Word 由来の `_Toc123456` を持つ見出しと、持たない見出し、`rsidR`・`&amp;`・`xml:space` を含む非見出し段落の文書で、
  出力から挿入した SDT と新しい bookmark の 2 要素を除くと、main part は入力とバイト単位で一致した。
- 既存の被覆 `_Toc123456` は使い回され（`PAGEREF _Toc123456`）、新しいブックマークは id 8（既存の最大 7 の次）、名前 `_Toc1`。
- 同じセッションで `\o 1-1` → `\o 1-2` の順に 2 つの TOC を入れると、2 つ目の見出しは `_Toc2` / id 2 になった
  （1 回目にステージした part を走査するので、`annotation_high_water` を更新しなくても重複しない）。
  その後の `add_bookmark("Other")` は id 2 ではなく次の値を返した。`add_bookmark("_Toc1")` は先頭 `_` で `InvalidValue`。
- `Place::Before(見出し)`: 見出し自身にブックマークが付き、`changed` と `first..n` の両方で bump される。
- `\b`: `names::descendants` は子を逆順に辿る先行順なので、集めて逆にすると葉（bookmark の印）は文書順になる。同じ段落内の
  start/end も正しく閉じる。
- ゲート: `Operation::Structure` は `add_bookmark` の `write_gate_w1_w3` 以上に厳しい。PAGEREF は常に dirty で結果が空
  （upstream の `PageReference` と同じ）。TOC 自体の begin は dg10a の `begin_dirty` の規則のまま。
- 見出しの判定: 名前があれば名前で、無ければ id で判定する（upstream と同じ）。`basedOn` の深さの上限、`\t` の
  id/名前の大文字小文字を区別しない照合、`\u` と `\o` の範囲の組み合わせも upstream どおり。#814 m1（`\t` の名前と id）は、
  FromHeadings では入力の選択に両方を使い、エントリの style を `toc N` で解決するので影響しない。Cached の経路の m1 は残る（#790 のまま）。
- 表・customXml・SDT の中の見出し: テスト `heading_links_and_locality` で確認済み。docPartGallery が "Table of Contents" の SDT の中は除外される。
- `git merge-tree --write-tree origin/main HEAD`: 衝突なし。`toc.rs` に触る open PR はない。manual_check にファイルは足されていない。

## Findings
### m1（Minor）: section 幅の探索が、ブロック SDT や customXml の中の段落の `w:sectPr` を飛ばす
- 根拠: `section_width`（toc.rs:356）は `body.children()[pos..]` の直下の `w:p` と `w:sectPr` だけを見る。挿入位置と最終 sectPr の
  間にある、ブロック SDT の中の段落が節区切りを持っていると、次の節の幅を使う（タブ位置が違うだけで、ファイルは壊れない）。
  列があると `(width - space*(n-1))/n` を整数で割る点も、upstream（小数のまま）と違う。
- 修正案: `BodyIndex` の段落順で、挿入点以降の最初の `pPr/sectPr` を探す。

### m2（Minor）: 手書きの変異 3 つの結果が PR 本文に無い
- 根拠: タスク仕様の受け入れ条件「テストが落ちることを PR 本文に書く」。読む限りでは、`nextName` の変異は `PAGEREF _Toc2` の
  assert で、`\t` の置き換えを外す変異は `heading_field_text` の `>A B result-C<` で、フィールド命令を読む変異も同じ assert で落ちる。
- 修正案: 3 つを実際に入れて落ちるテスト名を PR 本文に書く。

### m3（Minor）: `\w` の保持のテストが、区切りの `<w:tab/>` で通ってしまう
- 根拠: tests/toc.rs の `heading_field_text` の後半は `toc.contains("<w:tab/>")` だけを見る。PAGEREF 前の区切り run にも
  `<w:tab/>` があるので、`preserve_tab_in_entries` を無視する変異でも通る。
- 修正案: タイトルの run の中で `A` と `B` の間に `<w:tab/>` があることを見る。

### n1（nit）: `\p ""` の区切りが空の `w:t` になる
- 根拠: upstream は `entryAndPageNumberSeparator || new Tab()` で、空文字ならタブ。こちらは空の `<w:t xml:space="preserve"/>`。
- 修正案: 空文字を `None` と同じに扱うか、`instruction()` で拒否する。

### n2（nit）: 空白だけの見出しの判定の空白集合が JS の `trim()` と違う
- 根拠: Rust の `trim` は U+FEFF を空白にせず、U+0085 を空白にする。JS は逆。
- 修正案: 必要なら `trim_matches` で JS の集合に合わせる。気にしないならコメントで足りる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）
