# PR #978 レビュー（Opus, round 2）

対象: loop-du13 @ cd754bf4e1e5efa12eeb1c9ad193c17045c0c802

## 結論（先に）
round 1 の M1 と m1〜m3、n1 は挙動で解消を確認した。新しい `Document::body_ends_in_paragraph` と `section_tail` の carrier 判定を、
sdt・customXml・本文直下の `mc:AlternateContent`・範囲マーカー・textbox・変更履歴・フィールドの各形で壊しにいったが、
base の内容が追記側の節へ移る形も、拒否が増える形も見つからなかった。Blocker/Major は 0 で converged: yes。
ただし #969 のマージで main が進み、ADR-0038 の末尾がまた衝突している（m1）。マージ前に main の取り込みが要る。

## 前ラウンドの解消状況
- M1（altChunk / `mc:AlternateContent` の後ろで base が追記側の節へ移る）: 解消。プローブで、どちらも base の接頭辞がバイト単位でそのまま残り、
  その後ろの空段落が base の `w:sectPr` を運ぶ。手書き変異（`.is_some_and(is::<P>)` → `.is_some_and(|_| true)`）で
  `a_base_ending_in_an_alt_chunk_…` と `a_base_ending_in_alternate_content_…` の 2 件が落ちる。
- m1（フィールド・履歴付き段落記号・`w:pPrChange` の拒否）: 解消。3 形とも carrier になる。ADR note と PR 本文の「Decisions」に記録あり。
- m2（main と衝突、CI 無し）: 取り込みは済み（ADR の note は main 側の du14 の 3 節と du13 の節が両方残っていることを確認）。
  CI は Rust・docx の Node・harness・python-docx 読み戻し・Python binding (ubuntu) が緑、libreoffice と Python binding (windows) は本レビュー時点で pending。
  ただし main が再び進み衝突している（下の m1）。
- m3（note id・`docPr` id のテスト）: 解消。`footnote_and_endnote_ids_start_above_the_bases` と
  `image_doc_pr_ids_are_unique_against_a_base_with_drawings` が追加され緑。
- n1: 解消（比較を外しコメントで理由を書いた）。
- n2〜n4: follow-up（PR 本文に明記）。

## 壊しにいったもの（すべて `Ok` で正しい、または妥当な拒否）
load.rs の `base()` で組んだ base に `plan_para("new")` を 1 つ追記したプローブ（コミットしない）:

| base の末尾（本文 `w:sectPr` の直前） | 結果 |
| --- | --- |
| `w:sdt` の中の段落 / `w:customXml` の中の段落 / `mc:AlternateContent` の Choice の段落 | carrier。base の接頭辞はバイト同一、2 節 |
| 最後の段落の後ろに `bookmarkEnd` / `commentRangeEnd` / `permEnd` / `moveToRangeEnd` / `proofErr` | 最後の段落の `pPr` に区切り。マーカーは区切りの段落の後、追記内容の前に残り、範囲は追記内容へ広がらない |
| 段落記号が `w:moveTo` / `w:del` / `w:rPrChange` | carrier（InsideRevision / TrackedPropertyChange 扱い） |
| 段落の中身だけが `w:ins`（段落記号は履歴なし） | 最後の段落に区切り（正しい） |
| 最後の段落が VML textbox や run 内 `mc:AlternateContent` の textbox を含む | 外側の本文段落に区切り（textbox の段落には入らない） |
| 本文が `w:sectPr` だけ | carrier、2 節 |
| 最後の段落が既に `pPr/sectPr` を持つ | carrier、3 節。base の 2 つの節は変わらない |
| 複数段落にまたがる TOC の `end` が最後の段落（`updateFields` あり） | carrier（InsideField）。opt-in 無しは `STALE_FIELDS` 相当の `StaleFieldRisk` |
| `end` の無い開いたフィールドで終わる（壊れた入力） | `InsideField at /base` で拒否（バイトを返さない）。妥当 |

手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`（`--test-threads=2`）緑、`packages/docx/test/*.test.mjs` 141/141 緑。

## Findings

### m1（Minor）: main と再び衝突している
- 根拠: `git merge-tree --write-tree HEAD origin/main` が `docs/adr/0038-docxjs-compatible-api.md` で CONFLICT（#969 の note）。
  `doc.rs`・`plan.schema.json`・`normalize.mjs` は自動で合わさる。
- 修正案: main を取り込み、ADR の note は両方残す。マージ前に CI を再確認する。

### n1（nit）: ADR note が範囲マーカーと `proofErr` を無視することを書いていない
- 根拠: note は「anything but a paragraph」とだけ書き、`body_ends_in_paragraph` が `names::ANCHORS` と `proofErr` を飛ばすこと
  （マーカーは区切りの段落の後ろに残る）は PR 本文にしか無い。
- 修正案: note に一文足す。

### n2（nit）: `body_ends_in_paragraph` のマーカー判定が名前空間を見ない
- 根拠: `ANCHORS.contains(&e.name().local())` と `is_w` はローカル名だけを比べる。別名前空間の同名要素が本文直下にあると
  マーカー扱いで飛ばされ、その要素が中身を持てば追記側の節へ移りうる。現実の文書ではまず起きない（未確認の理論上の穴）。
- 修正案: `is_w` を名前どおり `w:` 名前空間で比べる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
