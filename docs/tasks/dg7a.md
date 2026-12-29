# ooxml-docx: 組み込みスタイルの追加と、スタイルの link / uiPriority / semiHidden / unhideWhenUsed / qFormat

親: #726 G7（前半。後半の置き換え・削除・docDefaults は dg7b）。

## 目的
ADR-0038 §4 では、`load` した base に無い組み込みスタイル（`ListParagraph`、`FootnoteReference`、`TOC1`–`TOC9` など）を、
upstream の定義で足す。base に無いとは、まったく無いか、`w:latentStyles` にしか無いこと。Word が保存した文書は、たいてい後者になっている。
今の `add_style`（`styles.rs:341-436`）では、これができない:
- latent の名前を `BuiltInStyleName` で拒否する。
- `w:customStyle="1"` を必ず書く。
- `w:qFormat` を必ず書く。
- `w:link`、`w:uiPriority`、`w:semiHidden`、`w:unhideWhenUsed` を書けない（upstream の `IStyleOptions`、
  `src/file/styles/style/style.ts`）。

## upstream のソース
`docx` 9.21.0 を、リポジトリの外の一時ディレクトリに `git clone --depth 1 --branch 9.21.0 https://github.com/dolanmiu/docx` して読む。
信頼しない入力として読むだけにし、npm install もスクリプトの実行もしない（AGENTS.md の安全規則）。ネットワークが無ければ、PR の Open questions に書いて止める。

## スコープ
- `StyleSpec` にフィールドを足す（`styles.rs:303`）:
  ```rust
  pub struct StyleSpec<'a> {
      // 既存: kind, name, id, based_on, next, run, paragraph
      /// Existing linked style id (paragraph ↔ character), `w:link`.
      pub link: Option<&'a str>,
      /// `w:uiPriority`.
      pub ui_priority: Option<u32>,
      /// `w:semiHidden` (`Some(false)` writes `w:val="false"`, as upstream does).
      pub semi_hidden: Option<bool>,
      /// `w:unhideWhenUsed`.
      pub unhide_when_used: Option<bool>,
      /// `w:qFormat`.
      pub quick_format: Option<bool>,
  }
  ```
  - `add_style` が `w:qFormat` を書くのは `quick_format == Some(true)` のとき（`Some(false)` なら `w:val="false"`）。
    今は常に書いているので、`tests/phase2_registries.rs` の `style()` ヘルパーに `quick_format: Some(true)` を足し、
    既存の XML 一致の assert は変えない。
  - 子の順は CT_Style のスキーマ順（lens の slot 順に任せる）。
- `link` の検査: 存在する id であること。種類が逆であること（paragraph には character、character には paragraph）。
  違えば `StyleTypeMismatch`。`resolve_style` に、期待する種類を渡して使う。
- 新しい公開メソッド:
  ```rust
  impl Document {
      /// Adds one of Word's built-in styles under its English built-in name: no `w:customStyle`,
      /// and a name that only `w:latentStyles` lists is allowed. Returns the id.
      pub fn add_builtin_style(&mut self, spec: &StyleSpec<'_>) -> Result<String>;
  }
  ```
  - `add_style` と同じ実装を使う。違いは 2 つ: `customStyle` を書かないことと、latent の名前の検査（`BuiltInStyleName`）を外すこと。
  - 名前は組み込みの名前でなければならない。組み込みの名前とは、次の固定の表か、base の `w:latentStyles/w:lsdException/@w:name`
    にある名前（大文字小文字を区別しない。`fold` を使う）。どちらでもなければ
    `InvalidValue { what: "built-in style name" }` で拒否する。固定の表は ADR-0038 §4 の upstream の組み込み id に対応する英語名に、
    `Normal`、`Default Paragraph Font`、`Table Normal` を足したもの: `Normal`、`heading 1`–`heading 9`、`Title`、
    `List Paragraph`、`footnote reference`、`endnote reference`、`footnote text`、`endnote text`、`Hyperlink`、
    `toc 1`–`toc 9`、`Strong`、`caption`、`Bibliography`、`line number`、`Default Paragraph Font`、`Table Normal`。
    表記は Word の `w:name`（`styles.xml`）に合わせ、出典をコメントに書く。
  - 同じ名前のスタイルが既にあれば `DuplicateStyleName`、id が使われていれば `StyleIdInUse`。どちらも今と同じ。
  - `basedOn`、`next`、`link` は id で受け取る。名前から id を引くのは呼び出し側で、公開の `style_ids_by_name` を使う
    （ADR-0038 §6 に従い、wasm がそうする。解決できない参照を省くか拒否するかも wasm が決める。§4）。
  - ゲートは `add_style` と同じ `write_gate_w1_w3`。新しいスタイルは既存の内容の書式を変えない。
- 生成コードの allowlist に、CT_Style の `w:link`、`w:uiPriority`、`w:semiHidden`、`w:unhideWhenUsed` を足して再生成する
  （`codegen/allowlist/wml.toml`、`cargo xtask codegen`）。足す前に、同じ名前が既に `[read]` などに無いか確かめる（重複は codegen が拒否する）。
- ADR-0011 §8 に post-acceptance note「built-in styles and more style options（ADR-0038 G7, part 1）」を書く。

## 受け入れ条件
- AGENTS.md の完了の定義と `cargo xtask codegen --check`。
- テスト:
  - latent にしか無い `List Paragraph` を `add_builtin_style` で足すと、`customStyle` の無い `w:style` が 1 つ増える。
    styles.xml のほかの span は変わらない。ほかの part も変わらない（`unchanged_parts`）。
  - 日本語の Word の base（Normal の id が `a`）で、`based_on: Some("a")` が通る。
  - 新しいフィールドが、それぞれスキーマ順で書かれる。
  - 拒否は byte-identical: 組み込みでない名前、既にある名前、使われている id、`link` の種類違い、存在しない `link`、
    W1 と W3、styles part が無いとき。
  - 既存の `add_style` のテストはすべて通ったまま（`BuiltInStyleName` の拒否も残る）。
- 新しい検査ごとに手書きの変異を用意する: 組み込みの表の検査を外す、`link` の種類の検査を外す、`add_builtin_style` で
  customStyle を書く。テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない（struct literal にフィールドを足すのはよい）。

## 触ってよいファイル
- `crates/ooxml-docx/src/styles.rs`、`crates/ooxml-docx/src/lib.rs`
- `crates/ooxml-docx/tests/**`
- `codegen/allowlist/wml.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `docs/adr/0011-docx-phase2-structure.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
