# ooxml-docx: 表を作る（グリッド・幅・レイアウト・行の高さ・見出し行・横結合・縦結合）

親: #726 G3（前半）。依存なし。後半の dg3b（罫線・網掛け・セル余白）がこれに依存する。

## 目的
今の `tables.rs` は既存の表の行・列の編集だけで、表を作れない。docx 9.21.0 の `new Table({ rows: [new TableRow({ children:
[new TableCell({...})] })], width, columnWidths, layout, … })` の構造を 1 回の呼び出しで作る。セルの中身は、作られた各セルの
空の段落を起点に既存の API（dg2b の `insert_paragraph_with` / `insert_runs`、`set_cell_text`、入れ子の表ならこの API 自身）で入れる。

## スコープ
- `tables.rs` に公開型を足す（`#[non_exhaustive]` と `Default`。dg3b が後からフィールドを足す）:
  ```rust
  pub enum TableWidth { Auto, Nil, Dxa(u32) /* twips */, Pct(u32) /* 1/50 %、5000 = 100 % */ }   // CT_TblWidth
  pub enum TableLayout { Autofit, Fixed }                                                       // w:tblLayout
  pub enum TableAlignment { Left, Center, Right }                                               // w:tblPr/w:jc
  pub enum RowHeightRule { Auto, AtLeast, Exact }
  pub enum CellVAlign { Top, Center, Bottom }                                                   // w:vAlign
  pub struct TableSpec { pub width: Option<TableWidth>, pub column_widths: Vec<u32>, pub layout: Option<TableLayout>,
                         pub alignment: Option<TableAlignment>, pub indent: Option<TableWidth>, pub rows: Vec<RowSpec> }
  pub struct RowSpec { pub height: Option<(u32, RowHeightRule)>, pub header: bool, pub cant_split: bool, pub cells: Vec<CellSpec> }
  pub struct CellSpec { pub width: Option<TableWidth>, pub span: u32 /* w:gridSpan、1 なら書かない */,
                        pub v_merge: Option<CellMerge> /* 既存の CellMerge を使う */, pub v_align: Option<CellVAlign> }
  pub struct InsertedTable { pub table: TableRef, pub cells: Vec<Vec<ParaRef>> /* 各セルの空の段落 */ }
  ```
- `Document::insert_table(&mut self, place: Place, spec: &TableSpec) -> Result<InsertedTable>`: `place` の段落の前か後ろ、
  同じ容器（本文・セル・ヘッダー・フッター・脚注・コメント。`container_at` が扱うもの）に `w:tbl` を入れる。
  書くもの: `w:tblPr`（`w:tblW`、`w:jc`、`w:tblInd`、`w:tblLayout`。`None` のものは書かない）、`w:tblGrid` と
  `w:gridCol w:w`、各行の `w:tr`（`w:trPr` に `w:trHeight w:val w:hRule`、`w:tblHeader`、`w:cantSplit`。どれも無ければ `w:trPr` を書かない）、
  各セルの `w:tc`（`w:tcPr` に `w:tcW`、`w:gridSpan`、`w:vMerge`（`Restart` は `w:val="restart"`、`Continue` は属性なし）、`w:vAlign`）と
  空の `w:p` 1 つ。`w14:paraId`・rsid は書かない。
- 置き場所の規則: `insert_paragraph` と同じ近傍の検査（`check_structure_neighbour`、wrapper の中は `UnsupportedContext`）。
  `Place::After(p)` で `p` が本文の最後の段落で、その `w:pPr` が文書の最後の `w:sectPr` を持つとき（ADR-0004 A2 の形）は、
  表が `w:sectPr` の後ろの節に入ってしまうので `SectionBreakAtEnd` で拒否する（呼び出し側は先に段落を足す）。
- 検査（すべて変更前、`InvalidValue` か既存の `InconsistentGrid`）:
  - 行が 1 つ以上、各行のセルが 1 つ以上、`column_widths` が 1 つ以上。`span` は 1 以上。
  - 各行で Σ `span` = `column_widths.len()`（`gridBefore` / `gridAfter` は書かない）。違えば `InconsistentGrid`。
  - `v_merge: Continue` のセルは、上の行の同じグリッド列から同じ `span` で始まるセルが `Restart` か `Continue` であること。
    最初の行の `Continue` も拒否。
  - `Pct` は `ST_DecimalNumberOrPercent` の範囲、`Dxa` は `u32`（スキーマの範囲）。`trHeight` は `ST_TwipsMeasure`。
- 返り値の `cells[r][c]` は、この呼び出しの直後の `ParaRef`。後で同じ story に段落を足すと番号がずれるので、doc コメントで
  「後ろのセルから埋める、または `Paragraph::cell_ref` で引き直す」と書く。
- gate: `Operation::Structure`。返す前に `table_changed` 相当の再索引をし、後ろの段落の generation を上げる。
- 生成型: `w:tblPr` `w:tblW` `w:jc`（表、`CT_JcTable`）`w:tblInd` `w:tblLayout` `w:trHeight` `w:tblHeader` `w:cantSplit`
  `w:vAlign` を allowlist の `[write]` に足す（`w:tbl` `w:tr` `w:tc` `w:tblGrid` `w:gridCol` `w:tcPr` `w:tcW` `w:gridSpan`
  `w:vMerge` `w:trPr` は既にある）。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 2×3 の表、横結合（span 2）、縦結合（restart → continue ×2）、見出し行、行の高さ（3 種の rule）、固定レイアウト、Pct と Dxa の幅、
  を本文に作って読み戻すテスト。作った表に既存の `insert_rows` / `merge_cells` / `set_cell_text` が通る（グリッドが一貫している）こと。
- セルの中の段落の前に入れ子の表を作るテスト、ヘッダーと脚注の中に作るテスト。
- 各検査の拒否と `SectionBreakAtEnd` の byte-identical テスト。T2（挿入点の外の span が変わらない）のテスト。
- python-docx で読めること: `examples/manual_check.rs` に 1 ケース足し、`tests/oracle/phase2_registries.py` に、行数・列数・
  セルのテキスト・結合セル（python-docx が同じ `_tc` を返す）を読む検査を足す。
- ADR-0011 に post-acceptance note（「ADR-0038 G3a」: §7 の拡張としての `insert_table`、書く要素、検査）。

## 触ってよいファイル
- `crates/ooxml-docx/src/tables.rs`、`crates/ooxml-docx/src/structure.rs`（`container_at` などを共有するのに要る分だけ）、
  `crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`、`crates/ooxml-docx/examples/manual_check.rs`
- `codegen/allowlist/wml.toml`、`codegen/overrides.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `bindings/python/src/errors.rs`（新しい Error 変種を足したときだけ）
- `docs/adr/0011-docx-phase2-structure.md`

## 決定（Claude、2026-12-27。worker は変えない）
- `w:tblStyle` と `w:tblLook` は書かない（表スタイルは ADR-0038 で後の ADR）。
- セルの `textDirection`、表の `float`（`w:tblpPr`）、`visuallyRightToLeft`（`w:bidiVisual`）は M1 の契約外。この単位では書かない。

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
