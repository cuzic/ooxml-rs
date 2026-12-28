# ooxml-docx: スタイルの置き換えと削除、docDefaults の置き換え

親: #726 G7（後半。dg7a と dg2a の後）。

## 目的
ADR-0038 §3 では、upstream の `styles.default.*` と `paragraphStyles` / `characterStyles` のうち、blank base に既にある id を
`styles.replace`（定義をまるごと置き換える）で、upstream の規則 (a) で消すスタイルを `styles.remove` で、
`styles.default.document` を `docDefaults` の置き換えで表す。upstream は `DocumentDefaults` を指定された run / paragraph だけで
作る（`src/file/styles/defaults/document-defaults.ts`）。
pPr / rPr は `plan_run` / `plan_paragraph` を通すので、dg2a で広げた `RunFormat` / `ParagraphFormat` がそのままスタイルにも使える。

## スコープ
- 公開 API（`styles.rs`）:
  ```rust
  impl Document {
      /// Replaces the definition of an existing paragraph or character style: its name, basedOn,
      /// next, link, uiPriority, semiHidden, unhideWhenUsed, qFormat, pPr and rPr become `spec`'s.
      pub fn replace_style(&mut self, id: &str, spec: &StyleSpec<'_>) -> Result<()>;
      /// Removes a style that nothing refers to.
      pub fn remove_style(&mut self, id: &str) -> Result<()>;
      /// Replaces `w:docDefaults`' run and paragraph properties with exactly the `Prop::Set` values given.
      pub fn replace_doc_defaults(&mut self, run: &RunFormat, paragraph: &ParagraphFormat) -> Result<()>;
  }
  ```
- `replace_style`:
  - `id` はちょうど 1 つのスタイルを指すこと（`resolve_style`。種類は `spec.kind`）。paragraph か character だけを受け付け、
    それ以外は `InvalidValue`。`spec.id` は `None` か `id` と同じであること（違えば `InvalidValue`）。
  - 残すもの: `w:styleId`、`w:type`、`w:default`、`w:customStyle` の属性。spec で表せない子（`w:aliases`、`w:autoRedefine`、`w:hidden`、
    `w:locked`、`w:personal*`、`w:rsid`）。
  - 置き換えるもの: spec が表す子。spec で `None` / 空の項目は、その子を消す。
  - 書き方: 古い子を消してから、slot 順に入れる。同じ `w:style` 要素の中だけを変える（ADR-0001 の局所性）。
  - 名前がほかのスタイルの名前と同じなら `DuplicateStyleName`（自分自身は除く）。
  - `basedOn` が自分自身を指すか、置き換えた後の basedOn の鎖が輪になるなら `StyleCycle`（既存の variant）で拒否する。
  - `next` / `link` の検査は `add_style` / dg7a と同じ。
- `remove_style`:
  - 拒否するとき: 本文と全 story の `w:pStyle` / `w:rStyle` / `w:tblStyle` から参照されているとき。
    styles、numbering、settings の各 part の `basedOn` / `next` / `link` / `numStyleLink` / `styleLink` / `clickAndTypeStyle` /
    `defaultTableStyle` から参照されているとき。どちらも新しい variant `Error::StyleInUse { id }` にする
    （`error.rs` の `kind()` と表、テストの一覧に足す。`bindings/python/src/errors.rs` の分類表にも `(("docx", "StyleInUse"), Category::InvalidInput)` を足す）。
  - `w:default` が on のスタイルも拒否する（`InvalidValue`）。
  - 参照の走査は `used_style_ids` を土台にし、story parts も見るよう広げる。
- `replace_doc_defaults`: `w:docDefaults/w:rPrDefault/w:rPr` と `w:pPrDefault/w:pPr` の中身を、spec の `Prop::Set` の値だけにする。
  `Keep` と `Remove` は「書かない」と同じ。足りない容器は slot 順に作り、空になった容器は残す。
  pPr に character 用の検査は要らない（段落の既定値なので）。
- ゲート: 3 つとも `write_gate()`（`Operation::Style`、最も厳しい。ADR-0038 §4 の「style edits are stricter」）。
  既存のスタイルを変えると、それを使うすべての内容の見た目が変わるため。
  ほかに、`styles_ambiguous` のときは `AmbiguousStylesPart`、styles part が無いときは `NoStylesPart`。
- 生成コードの allowlist に、`w:docDefaults`、`w:rPrDefault`、`w:pPrDefault` と、その中の `w:rPr` / `w:pPr`（CT_RPr / CT_PPrGeneral）
  を足して再生成する。重複がないか先に確かめる。
- ADR-0011 §8 に post-acceptance note「replace / remove styles, docDefaults（ADR-0038 G7, part 2）」を書く。

## 受け入れ条件
- AGENTS.md の完了の定義と `cargo xtask codegen --check`。
- テスト:
  - `replace_style` で `Heading1` の pPr / rPr / name / basedOn が置き換わり、`w:rsid` と `w:default` は残る。
    styles.xml のほかの `w:style` の span は変わらない。
  - `remove_style` で参照の無い `TOC1` が消える。参照のある `TOC1` は `StyleInUse` になる
    （本文の pStyle からの参照と、別スタイルの basedOn からの参照の 2 通り）。
  - `replace_doc_defaults`: docDefaults の無い styles part と、ある styles part の両方で試す。
  - dg2a で足した `RunFormat` / `ParagraphFormat` の全フィールドが、スタイルと docDefaults の両方に書けることを 1 つのテストで回す（表で回す）。
  - 拒否は byte-identical: W1 / W2 / W3（W2 は base に `TOC` があって opt-in していないとき）、存在しない id、種類違い、table スタイル、
    名前の重複、basedOn の輪、参照されているスタイルの削除、default スタイルの削除。
- 新しい検査ごとに手書きの変異を用意する: 参照の走査から story を外す、輪の検査を外す、ゲートを `write_gate_w1_w3` に弱める、
  残すべき子（rsid）を消す。テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/styles.rs`、`crates/ooxml-docx/src/error.rs`、`crates/ooxml-docx/src/lib.rs`、
  `crates/ooxml-docx/src/format.rs`（`plan_run` / `apply_*` を styles から使うための可視性の変更だけ）
- `crates/ooxml-docx/tests/**`、`bindings/python/src/errors.rs`（分類表の 1 行だけ）
- `codegen/allowlist/wml.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `docs/adr/0011-docx-phase2-structure.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
