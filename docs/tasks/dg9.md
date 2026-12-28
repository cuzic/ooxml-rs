# ooxml-docx: 書式つきの段落を内容に持つ脚注・文末脚注

親: #726 G9（dg2b の後）。

## 目的
upstream の `footnotes: { 1: { children: [new Paragraph({...})] } }` を、ooxml-docx の公開 API で書けるようにする。
今の `add_footnote` / `add_endnote`（`notes.rs:103-110`）は、プレーンテキストの段落しか書けない。
upstream の形（`src/file/footnotes/footnote/footnote.ts`、`note-paragraph.ts` の `withNoteMark`、`run/footnote-ref-run.ts`）:
- 呼び出し側の段落をそのまま書く。`FootnoteText` のスタイルは付けない。
- 最初の段落の `w:pPr` の直後に、参照記号の run（`w:rStyle="FootnoteReference"` と `w:footnoteRef`）を入れる。
- 最初の子が段落でない（表の）ときは、参照記号だけの段落を先に置く。表は G3 の範囲なので、この unit では扱わない。

## upstream のソース
`docx` 9.21.0 を、リポジトリの外の一時ディレクトリに `git clone --depth 1 --branch 9.21.0 https://github.com/dolanmiu/docx` して読む。
信頼しない入力として読むだけにし、npm install もスクリプトの実行もしない（AGENTS.md の安全規則）。ネットワークが無ければ、PR の Open questions に書いて止める。

## スコープ
- 公開 API（`notes.rs`）。段落の内容の型は dg2b の `NewParagraph`（名前が変わっていれば dg2b に従う）:
  ```rust
  impl Document {
      pub fn add_footnote_blocks(&mut self, at: RunPosition, blocks: &[NewParagraph]) -> Result<NoteId>;
      pub fn add_endnote_blocks(&mut self, at: RunPosition, blocks: &[NewParagraph]) -> Result<NoteId>;
  }
  ```
  - 段落の書き出しは dg2b の `insert_paragraph_with` と同じ `pub(crate)` の書き出しを使い、`make_note` を段落の列を受け取る形に広げる。
    文字列の段落の版は、今の出力を変えない（`FootnoteText` も今のまま）。
  - 参照記号の run: 最初の段落の `w:pPr` の直後に、`styled_run(.., "FootnoteReference")` / `"EndnoteReference"` で入れる。
    本文側の参照 run は今の `add_note` と同じ。
  - `NewParagraph` が持てるもの（書式付きの run、tab、改行）は、注の part でも本文と同じに書く。
    ハイパーリンク、画像、フィールドは、注を作った後に、注の story の段落に対して既存の `insert_hyperlink` / `insert_image`（dg8）/
    `insert_field` / dg2b の `insert_runs` で足す（dg2b と同じ組み立て方）。この unit では新しく作らない。
- 拒否（すべて byte-identical）:
  - `blocks` が空のとき（`InvalidValue { what: "note content" }`）。upstream は空の注を書くが、CT_FtnEdn は block を 1 つ以上要る。
    JS 側の既知の差として、ADR-0038 の実装 unit が記録する。
  - dg2b の段落の検査（不正な値、存在しないスタイルなど）は、注の part を作る前にすべて行う。
  - 今の `add_note` の拒否（W2 の `Operation::Structure`、本文以外の位置、`NoteIdsExhausted`、`InvalidNotePart` ほか）は今のまま。
- 原子性: 注の part の作成と本文の参照の挿入は、今と同じく 1 つの `RegistryPlan` で行う。途中の `Err` で何も残さない。
- ADR-0015 §4 に post-acceptance note「notes with formatted paragraphs（ADR-0038 G9）」を書く。

## 受け入れ条件
- AGENTS.md の完了の定義。
- テスト:
  - 2 段落の脚注。1 段落目は太字の run と pStyle あり、2 段落目は配置あり。参照記号の run が 1 段落目の pPr の直後にある。
  - footnotes part が無い文書では、part、relationship、content type と区切りの注が作られる（今の `add_footnote` と同じ）。
  - 文末脚注でも同じ。
  - 作った注の段落に `insert_hyperlink` で外部リンクを足すと、relationship が注の part の `.rels` にできる（組み立て方の確認）。
  - 既存の `add_footnote` / `add_endnote` の出力 bytes が変わらない。
  - 拒否: 空の blocks、存在しないスタイル、W2、本文以外の位置。どれも byte-identical。
- 手書きの変異: 参照記号を pPr の前に入れる、空の blocks を受け付ける。テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/notes.rs`、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/structure.rs`（dg2b の段落の書き出しを `pub(crate)` で使うための可視性の変更だけ）（`pub(crate)` にするための可視性の変更だけ）
- `crates/ooxml-docx/tests/**`
- `docs/adr/0015-docx-phase3-review-features.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
