# ooxml-docx: 書式付きの run から段落を作る（明示の改ページ・改段・改行とタブ）

親: #726 G2（後半）。依存: dg2a（`RunFormat` / `ParagraphFormat` の拡張）。

## 目的
今の `insert_paragraph(place, text, spec)` は 1 つの run の平文しか書けない。docx 9.21.0 の
`new Paragraph({ children: [new TextRun({...}), new Tab(), new PageBreak(), …], alignment, spacing, … })` を、
書式付きの複数の run と段落書式で 1 回の呼び出しで作れるようにする。既存の段落の末尾や run の後ろへ run を足す API も作る
（ハイパーリンク・画像・フィールド・脚注参照は既存の API（`insert_hyperlink`、`insert_image`、`insert_field`、`add_footnote`）が
`RunPosition` で入れるので、それらと交互に並べられるようにするため）。

## スコープ
- `structure.rs` に公開型を足す（名前は既存に合わせて調整してよい。`#[non_exhaustive]` と `Default` は既存の型に合わせる）:
  ```rust
  pub enum RunPiece { Text(String), Tab, Break(BreakKind) }
  pub enum BreakKind { Line, Page, Column }          // w:br、w:br w:type="page"、w:br w:type="column"
  pub struct NewRun { pub pieces: Vec<RunPiece>, pub style: Option<String> /* w:rStyle、id */, pub format: RunFormat }
  pub struct NewParagraph { pub style: Option<String> /* w:pStyle、id */, pub format: ParagraphFormat, pub runs: Vec<NewRun> }
  ```
  `RunPiece::Text` の中の `\t` と `\n` は今の `map_text` と同じく `w:tab` / `w:br` にする。
- `Document::insert_paragraph_with(&mut self, place: Place, p: &NewParagraph) -> Result<ParaRef>`:
  `insert_paragraph` と同じ置き場所・同じ検査（容器: 本文・セル・ヘッダー・フッター・脚注・コメント。最後の本文段落の後ろでは
  `w:sectPr` を新しい段落へ移す、`SectionBreakAtEnd` など）で、`w:pPr`（`pStyle` と `format`）と run 列を書く。
  `w:pPr` の中身は dg2a の planner を空の容器に対して使って作る（`Prop::Clear` と `Keep` は何も書かない）。
- `Document::insert_runs(&mut self, at: RunPosition, runs: &[NewRun]) -> Result<RunRef>`: 段落の末尾か、段落直下の run の後ろに
  run を足し、最初の新しい run を返す。置き場所の検査と位置の計算は `insert_image` と同じ `run_insertion_point`（`images.rs`）を使う
  （ハイパーリンクの中の run の後ろは `NestedHyperlink`）。
- gate: `insert_paragraph_with` は `Operation::Structure`。`insert_runs` は `Operation::Text`、ただし `Page` か `Column` の改行を
  含むときは `Operation::Structure`（改ページは段落数と同じくページ割りを変える）。
- style は id で解決し（`resolve_style`、種類の不一致は今の拒否）、存在しない id は今の `UnknownStyle`。
- 拒否（すべて変更前）: 空の `runs` を持つ `NewRun`（`pieces` が空）は `InvalidValue`。`RunPiece::Text("")` も `InvalidValue`。
  段落の `runs` が空なのは可（空の段落）。深さの上限（`TooDeep`）と名前空間（`NamespaceNotInScope`）は今の `insert_paragraph` と同じ規則。
- 生成型: `w:br` は既に `[write]`。`w:br/@w:type` の書き込みに要るものがあれば allowlist に足す。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 本文・表のセル・ヘッダー・脚注の各容器で、書式付きの複数 run（太字・色・dg2a の新 property を 1 つ以上）、`Tab`、3 種の改行を持つ
  段落を作り、読み戻して run の数・テキスト・`w:rPr` を確かめるテスト。`Place::After(最後の本文段落)` で `w:sectPr` が移るテスト。
- `insert_runs` を `insert_hyperlink` / `insert_image` の後に呼び、run → ハイパーリンク → run の順に並ぶことのテスト。
- 各拒否の byte-identical テスト。T2（段落の外の span が変わらない）のテスト。
- python-docx で読めること: `examples/manual_check.rs` に 1 ケース足し、`tests/oracle/phase2_registries.py` に、段落のテキスト・
  run の `bold` / `italic` / `font.color.rgb`・改ページの有無を読む検査を足す（CI の docx-readback ジョブが回す）。
- ADR-0011 に post-acceptance note（「ADR-0038 G2b」: §9.1 の拡張としての 2 つの API、gate、拒否）。

## 触ってよいファイル
- `crates/ooxml-docx/src/structure.rs`、`crates/ooxml-docx/src/format.rs`、`crates/ooxml-docx/src/text.rs`、
  `crates/ooxml-docx/src/document.rs`（`write_pieces` を共有するのに要る分だけ）、`crates/ooxml-docx/src/images.rs`
  （`run_insertion_point` を共有するのに要る分だけ）、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`、`crates/ooxml-docx/examples/manual_check.rs`
- `codegen/allowlist/wml.toml`、`codegen/overrides.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `bindings/python/src/errors.rs`（新しい Error 変種を足したときだけ）
- `docs/adr/0011-docx-phase2-structure.md`

## 共通（ADR-0038 G 系の ooxml-docx 単位）
- 読むもの: AGENTS.md、docs/adr/0038-docxjs-compatible-api.md（§ "Rust gaps"、§1 plan sketch、§4、受け入れ基準 3・10・11）、
  ADR-0001（局所性 T1/T1b/T2）、ADR-0011 §1・§10（追加の順序と gate）、ADR-0007 §4（書式の書き方）、触るモジュールの既存コード。
- 公開 API は既存の命名・doc コメント・拒否の形に合わせる。検査と Layer 2 の dry run をすべて終えてから書く
  （`insert_paragraph`、`insert_section_break`、`create_list` の順序と同じ）。
- **`Err ⇒ byte-identical`**: 拒否ごとに、`Err` の後の `to_bytes()` が開いた入力とバイト単位で同一であることを確かめるテストを付ける。
- 局所性: 変わるのは対象の要素の span と、仕様に書いた registry（新しい part・関係・content type）だけ。T2 の span diff テストを付ける
  （`tests/common` の `diff_range` などを使う）。
- 出力は決定的: 乱数（`RandomState` など）・時刻を使わない。同じ入力と同じ呼び出し列なら同じバイト（ADR-0038 受け入れ基準 11）。
- 値の検査は **スキーマが許す範囲**（ECMA-376 の型、`reference/` の XSD）で行う。Word の UI の上限など、スキーマ外の範囲で拒否しない。
  XML に書けない文字は既存どおり `InvalidXmlChar`。
- 新しい `Error` 変種はなるべく作らず既存の変種（`InvalidValue`、`UnsupportedContext`、`NoSectionProperties` など）を使う。
  作るときは `kind()`・`__error_samples`・`bindings/python/src/errors.rs` の表に足す（python ジョブが CI で回る）。
- 生成型が足りなければ `codegen/allowlist/wml.toml`（必要なら `codegen/overrides.toml`）に足し、`cargo xtask codegen` で再生成する。
  生成物を手で直さない。
- 新しい検査ごとに、それを壊す手書きの変異を 1 つ以上用意し、テストが落ちることを PR 本文に書く。
- 新しい公開 API・拒否は、下に書いた ADR の post-acceptance note に「ADR-0038 Gn」として記録する（ADR-0038 受け入れ基準 10）。
- 仕様に無い判断が要るときは実装で決めず、PR 本文の Open questions に書いて止める。
- cargo fmt は実行しない。git は使わない（ドライバが verify の後に commit する）。既存の `#[test]` を減らさず、既存の assert を弱めない。
