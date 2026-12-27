# ooxml-docx: 作る表の罫線・網掛け・セル余白

親: #726 G3（後半）。依存: dg3a（`insert_table`）、dg2a（`Border` / `Shading`）。

## 目的
docx 9.21.0 の `Table` の `borders` / `margins`、`TableCell` の `borders` / `shading` / `margins` を、dg3a の `insert_table` で書けるようにする。

## スコープ
- dg3a の型にフィールドを足す（`Option`、`None` は書かない）:
  - `TableSpec.borders: Option<TableBorders>`、`TableBorders { top, left, bottom, right, inside_h, inside_v: Option<Border> }`
    → `w:tblPr/w:tblBorders`（`w:top` `w:left` `w:bottom` `w:right` `w:insideH` `w:insideV`）。
  - `TableSpec.shading: Option<Shading>` → `w:tblPr/w:shd`。
  - `TableSpec.cell_margins: Option<CellMargins>`、`CellMargins { top, left, bottom, right: Option<TableWidth> }`
    → `w:tblPr/w:tblCellMar`（`w:top` `w:left` `w:bottom` `w:right`。`w:start` / `w:end` は書かない）。
  - `CellSpec.borders: Option<CellBorders>`、`CellBorders { top, left, bottom, right, inside_h, inside_v, tl2br, tr2bl: Option<Border> }`
    → `w:tcPr/w:tcBorders`。
  - `CellSpec.shading: Option<Shading>` → `w:tcPr/w:shd`。
  - `CellSpec.margins: Option<CellMargins>` → `w:tcPr/w:tcMar`。
- `Border` / `Shading` の書き方（属性、`w:themeColor` を書かないこと）は dg2a の `w:pBdr` / `w:shd` と同じ関数を使う。
- すべての `Option` が `None` の `TableBorders` / `CellBorders` / `CellMargins` は、空の要素を書かず要素ごと省く。
  値の検査は `TableWidth`（dg3a）と `Border` / `Shading`（dg2a）の既存の検査をそのまま使う。
- 生成型: `w:tblBorders` `w:tcBorders`（と各辺の `CT_Border`）`w:shd`（tblPr / tcPr の `CT_Shd`）`w:tblCellMar` `w:tcMar`（と各辺の
  `CT_TblWidth`）を allowlist の `[write]` に足す。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 表全体の 6 辺、セルの 8 辺、表とセルの網掛け、表とセルの余白を書いて読み戻すテスト（`w:tblPr` / `w:tcPr` の子の順序がスキーマ順であること）。
- 罫線・網掛け・余白を付けた `TableSpec` でも dg3a の検査（グリッドの不一致など）が変更前に拒否し、byte-identical であるテスト。
- ADR-0011 に post-acceptance note（「ADR-0038 G3b」）。

## 触ってよいファイル
- `crates/ooxml-docx/src/tables.rs`、`crates/ooxml-docx/src/format.rs`（`Border` / `Shading` を書く関数を共有するのに要る分だけ）、
  `crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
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
