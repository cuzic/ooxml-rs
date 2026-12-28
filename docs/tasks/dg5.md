# ooxml-docx: ヘッダー・フッターの part を作って節に付ける（default / first / even）

親: #726 G5。依存: dg4a（節の番号と `Section`）。

## 目的
今はヘッダー・フッターを読んで文字を直せるだけで、作れない。docx 9.21.0 の `sections[].headers` / `footers`
（`default` / `first` / `even`）を書けるように、新しいヘッダー・フッター part を作り、指定した節の `w:sectPr` に参照を書く API を作る。
中身は、新しい part の空の段落を起点に既存の API（dg2b の `insert_paragraph_with` / `insert_runs`、dg3a の `insert_table`、
`insert_field` の PAGE など）で入れる。

## スコープ
- `Document::add_header(&mut self, section: usize, kind: HeaderFooterType) -> Result<StoryIndex>` と
  `Document::add_footer(…)`（同じ形）。`HeaderFooterType` は `story.rs` の既存の型。
  1. 新しい part: `<w:hdr>`（`<w:ftr>`）に空の `w:p` を 1 つ。`w` を宣言する（`notes.rs` の `new_wml_xml` と同じ）。
     名前・content type（`…wordprocessingml.header+xml` / `footer+xml`）・main part からの関係（`…/relationships/header` / `footer`）は、
     `notes.rs` の `stage_word_part` と同じ規則で core の registry に足す（その関数が関係の id を返すように変えてよい）。
  2. 節 `section`（dg4a の番号）の `w:sectPr` に `w:headerReference w:type=<kind> r:id=<新しい id>`（`w:footerReference`）を書く。
     その節に同じ種類の参照が**直接**あれば、その `r:id` を新しい id に書き換える（古い part と関係は消さずに残す。
     ほかの節が参照していることがあるため）。`r` の接頭辞が範囲に無ければ、`insert_hyperlink` と同じく `NsDecl` で参照要素に宣言する。
  3. 新しい story を `stories` の末尾に足し（`refresh_note_story` と同じ形）、すべてのヘッダー・フッター story の `sections()`
     （`SectionUse`）を `section_uses` で計算し直す。返り値は新しい story の `StoryIndex`。その最初の段落は `ParaRef::new(story, 0)`。
- 参照を書いた節より後ろで、同じ種類の参照を直接持たない節は、新しい part を引き継ぐ（ECMA-376 Part 1 §17.10.5）。これを doc コメントに書き、
  テストで確かめる（`SectionUse` に現れる）。
- `First` は `w:titlePg` が無いと表示されず、`Even` は `settings/w:evenAndOddHeaders` が無いと表示されない。この API は
  `w:titlePg`（dg4a の `title_page`）も settings（G11）も書かない。表示されない種類を作ることは拒否しない（`SectionUse.displayed` が false）。
- 検査（変更前）: 番号の範囲外（dg4a と同じ変種）、節の `w:sectPrChange`（`TrackedPropertyChange`）、同じ種類の参照が節に 2 つ
  （`DuplicateProperty`）、書き換える参照の `r:id` が part の関係に無い（`RelIdReferenced`、`insert_section_break` と同じ）、
  新しい関係の id が part の `r:*` 属性で既に使われている（`RelIdReferenced`、`insert_hyperlink` と同じ）、core の registry の拒否。
- gate: `Operation::Structure`。
- 生成型: `w:hdr` `w:ftr` を allowlist の `[read]` から `[write]` へ移す（`w:headerReference` `w:footerReference` は既に `[write]`）。

## 受け入れ条件
- AGENTS.md の完了の定義。
- ヘッダーもフッターも無い文書、既に default ヘッダーがある文書（書き換え）、節が 3 つの文書（真ん中の節に付けて、3 つ目が引き継ぐ）で、
  3 種それぞれを作り、新しい story の最初の段落の後ろに既存の `insert_paragraph` で文字を入れて読み戻すテスト（dg2b には依存しない）。
  part 名・content type・関係・`[Content_Types].xml` を確かめる。
- 各拒否の byte-identical テスト。T2（main part は対象の `w:sectPr` の中だけが変わる）のテスト。
- python-docx で読めること: `examples/manual_check.rs` に 1 ケース足し、`tests/oracle/phase2_registries.py` に、各節の
  `header.is_linked_to_previous`、`header.paragraphs[0].text`、`first_page_header` / `even_page_header` を読む検査を足す。
- ADR-0011 に post-acceptance note（「ADR-0038 G5」: 新しい part の追加（§1・§2 の手順）、参照の書き換えと引き継ぎ、拒否）。

## 触ってよいファイル
- 新しい `crates/ooxml-docx/src/headers.rs`（または dg4a の節のファイル）、`crates/ooxml-docx/src/notes.rs`（`stage_word_part` /
  `new_wml_xml` を共有するのに要る分だけ）、`crates/ooxml-docx/src/document.rs`（story の追加と `section_uses` の再計算に要る分だけ）、
  `crates/ooxml-docx/src/story.rs`、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`、`crates/ooxml-docx/examples/manual_check.rs`
- `codegen/allowlist/wml.toml`、`codegen/overrides.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `bindings/python/src/errors.rs`（新しい Error 変種を足したときだけ）
- `docs/adr/0011-docx-phase2-structure.md`

## 決定（Claude、2026-12-27。worker は変えない）
- 参照の書き換えで古い part がどの節からも参照されなくなっても、part は残す（無劣化。拒否も削除もしない）。doc コメントに書く。
- `settings/w:evenAndOddHeaders` の書き込みは G11（dg11）が持つ。この単位では書かない。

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

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
