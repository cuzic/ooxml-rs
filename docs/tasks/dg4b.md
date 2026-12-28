# ooxml-docx: 節の段組みとページ番号（開始番号・書式）

親: #726 G4（後半）。依存: dg4a（`format_section` / `SectionFormat`）、dg6（`NumberFormat`）。

## 目的
docx 9.21.0 の `sections[].properties.column`（`count` / `space` / `separate` / `equalWidth` / `children`）と
`page.pageNumbers`（`start` / `formatType`）を、dg4a の `format_section` で書けるようにする。

## スコープ
- `SectionFormat` にフィールドを足す:
  ```rust
  pub columns: Prop<Columns>,              // w:cols
  pub page_numbering: PageNumbering,       // w:pgNumType の属性ごと
  pub struct Columns { pub count: u16, pub space: Option<u32>, pub separator: bool, pub equal_width: bool, pub widths: Vec<Column> }
  pub struct Column { pub width: u32, pub space: Option<u32> }   // w:col w:w w:space
  pub struct PageNumbering { pub start: Prop<u32>, pub format: Prop<NumberFormat> }   // w:pgNumType/@w:start、@w:fmt
  ```
  `Columns` の `Set` は `w:cols` を与えた値で置き換える: `w:num` は常に書く、`w:space` は `Some` のときだけ、`w:sep="1"` は
  `separator: true` のときだけ、`w:equalWidth` は既定値の解釈に頼らず常に `"1"` / `"0"` で書く、`equal_width: false` のときだけ子の `w:col`。
  `PageNumbering` は属性ごとの `Prop`（`start` だけ変えて `fmt` を残せる）。両方の属性が消えた `w:pgNumType` は、
  ほかの属性（`w:chapStyle` など）も子も無ければ要素ごと消す（`format.rs` の `attrs` と同じ規則）。
- 検査（変更前、`InvalidValue`）: `count` が 0、`equal_width: false` なのに `widths.len() != count`、`equal_width: true` で
  `widths` が空でない。`start` は `ST_DecimalNumber`（`i32` の範囲）。
- `NumberFormat` は dg6 が `numbering.rs` に足す `ST_NumberFormat` の enum を使う（ここで別の enum を作らない）。
- 生成型: `w:cols` `w:col` を allowlist の `[write]` に足す（`w:pgNumType` は既にある）。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 等幅 2 段、幅指定 3 段、区切り線、`start` だけ・`fmt` だけ・両方の `Set` と `Clear`、no-op のテスト。
  `insert_section_break` の後半が `w:pgNumType/@w:start` を落とす既存の挙動と組み合わせても、`format_section` で後から `start` を書けるテスト。
- 各拒否の byte-identical テスト。
- python-docx はページ番号・段組みを読まないので、raw XML の読み戻しで確かめる。
- ADR-0011 に post-acceptance note（「ADR-0038 G4b」）。

## 触ってよいファイル
- dg4a が節の API を置いたファイル（`crates/ooxml-docx/src/structure.rs` か `crates/ooxml-docx/src/sections.rs`）、
  `crates/ooxml-docx/src/format.rs`（共有する planner の分だけ）、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`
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

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
