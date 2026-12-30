# PR #795 レビュー（Opus, round 1）

対象: loop-dg9 @ 338b294150a9e25e9787da502fe83f62c4733658

## 結論（先に）
`add_footnote_blocks` / `add_endnote_blocks` はタスク仕様 dg9 どおり。検査（空の blocks、段落・文字スタイル、run の中身）はすべて part の複製を作る前に行われ、注の part・関係・content type・styles・settings の追加は既存の `add_note` と同じ 1 つの `RegistryPlan` で入る。旧 API（文字列版）の出力は merge-base とバイト単位で同一だった。converged: yes（Blocker/Major なし）。Minor 2 件と nit 1 件は follow-up でよい。

## 前ラウンドの解消状況
round 1 なので無し。

## 確認したこと（プローブ。コミットしていない）
- 構造: part の無い文書では separator `-1` と continuationSeparator `0` が作られ、settings の footnotePr/endnotePr にも入る（テスト `formatted_notes_and_story_links`）。separator が `0`/`1` の既存 part（`sdk-ftEdNote.docx`）では、それを変えずに新しい注が `w:id="4"` になり、既存の id と重ならない。
- 参照記号: 1 段落目の `w:pPr` の直後に `rStyle=FootnoteReference`/`EndnoteReference` と `w:footnoteRef`/`w:endnoteRef` の run が入る。pStyle が無く直接書式だけの段落でも、`get_or_insert` が schema の順に pPr を前に置く（`note_mark_follows_direct_properties_without_a_style`）。2 段落目以降に参照記号は入らない。`FootnoteText` は付かない。本文側の参照 run は既存のまま。
- エスケープ: `x & <y>` は `x &amp; &lt;y&gt;` で書かれる。
- 拒否で bytes が変わらない: 空の blocks、存在しない段落スタイル、空の run、W2（`StaleFieldRisk`）、本文以外の位置（テスト）。文字スタイルを段落スタイルに渡した `StyleTypeMismatch` も、既存の注がある文書で保存結果が無変更の保存と同一（プローブ）。
- 旧 API のバイト互換: `add_footnote` / `add_endnote` を `sdk-ftEdNote.docx` と `sdk-HelloO14.docx` で実行した出力（と拒否の 2 文書）が、merge-base（41c03b14）の `notes.rs`/`structure.rs` と head とで同一。
- 手書きの変異: (a) 参照記号の run を `plan.write` の後（段落の末尾）に移す → `formatted_notes_and_story_links` が落ちる。(b) 空の blocks の検査を外す → `formatted_note_refusals_are_atomic` が落ちる。仕様の「参照記号を pPr の前に入れる」は、pPr が schema の順で挿入されるのでその形にはならない。(a) を代わりにした。
- 改ページ・段区切りの run は注の中でも受け付ける。仕様は「本文と同じに書く」としていて、既存の `insert_runs` も注の story で同じなので、指摘にしない。NewParagraph に節区切りと注の参照を持たせる手段は無い。
- manual_check のファイルの追加は無し（lo-check の expected.json への追加も不要）。
- mergeable: MERGEABLE。CI: libreoffice、python-docx read-back、Python binding (ubuntu) は緑。test/clippy/codegen と Python binding (windows) はレビュー時点で実行中。
- 手元: `cargo test -p ooxml-docx --all-features --test phase3a` 23 passed（1 ignored）。

## Findings

### m1（Minor）: PR 本文に手書きの変異の結果と、手元で回したもの・CI に任せたものの区別が無い
- 根拠: タスク仕様の受け入れ条件「テストが落ちることを PR 本文に書く」。本文は Verify の 1 行だけ。上の (a)(b) でレビュー側が確認済み。
- 修正案: PR 本文に変異 2 件の結果と、CI に任せた範囲を書き足す。

### m2（Minor）: 旧 API の出力が変わらないことのテストが段落の断片だけ
- 根拠: `tests/phase3a.rs` の `formatted_notes_and_story_links` 後半は `footnotes.xml` の 1 段落の部分一致だけを見る（codex の P2 と同じ）。挙動はプローブで同一を確認した。
- 修正案: 既存の `add_footnote` のテストに、part 全体（または保存結果全体）の期待値を 1 つ足す。

### n1（nit）: 太字のアサーションが `<w:b` の前方一致
- 根拠: `phase3a.rs:1207` は `<w:rPr><w:b` までしか見ないので、`Prop::Set(false)` の `<w:b w:val="0"/>` でも通る（codex の P3）。
- 修正案: `<w:b/>` まで含めて比べる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
