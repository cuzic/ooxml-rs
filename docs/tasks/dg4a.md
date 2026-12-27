# ooxml-docx: 節の番号付けと節の書式（用紙サイズ・向き・余白・開始の種類・表紙）

親: #726 G4（前半）。依存なし。dg4b（段組み・ページ番号）と dg5（ヘッダー・フッター）がこれに依存する。

## 目的
今は `insert_section_break` で節を分けられるだけで、節の書式を書けない。docx 9.21.0 の `sections[].properties`
（`page.size` / `page.margin` / `type` / `titlePage`）と、ADR-0038 §4 の「省略したフィールドは元の値、与えたフィールドは置き換え」を
書けるように、節を番号で指して `w:sectPr` の子を書く API を作る。

## スコープ
- 節の番号: 本文の直下の段落の `w:pPr/w:sectPr`（文書順）と、本文直下の最後の `w:sectPr` を順に 0, 1, … と数える。
  `insert_section_break` が認める節と同じ。表や content control の中の段落に `w:sectPr` がある文書は、下の API をすべて
  `UnsupportedContext` で拒否する（`insert_section_break` の "a section break inside a table" と同じ扱い）。
  本文の最後に `w:sectPr` が無いときの末尾の節は番号を持たない（`NoSectionProperties`）。
- 読み出し: `Document::section_count(&self) -> usize`、`Document::section(&self, i: usize) -> Option<Section<'_>>`。
  `Section` は `index()` と `raw() -> &RawNode`（その `w:sectPr`）だけを持つ（ADR-0038 §1 の `inspect` が読む）。
- 書き込み: `Document::format_section(&mut self, i: usize, f: &SectionFormat) -> Result<()>`。`SectionFormat` は `Default` で
  すべて `Keep` の `Prop<_>`（`format.rs` の `Prop`）:
  ```rust
  pub struct SectionFormat {
      pub page_size: Prop<PageSize>,       // w:pgSz w:w w:h [w:orient]
      pub margins: Prop<PageMargins>,      // w:pgMar の 7 属性（top right bottom left header footer gutter。CT_PageMar ではすべて必須）
      pub kind: Prop<SectionBreak>,        // w:type（既存の SectionBreak。Clear は w:type を消す = nextPage）
      pub title_page: Prop<bool>,          // w:titlePg（on/off は format.rs の on_off と同じ書き方）
  }
  pub struct PageSize { pub width: u32, pub height: u32, pub orientation: Option<Orientation> }   // twips
  pub enum Orientation { Portrait, Landscape }
  pub struct PageMargins { pub top: i32, pub right: u32, pub bottom: i32, pub left: u32, pub header: u32, pub footer: u32, pub gutter: u32 }
  ```
  `PageSize` の `Set` は `w:w` `w:h` を書き、`orientation: None` なら `w:orient` を消す。`w:code` など、書かない属性は残す。
  向きを変えても幅と高さを入れ替えない（入れ替えは呼び出し側。upstream の `LANDSCAPE` の入れ替えは JS が行う、ADR-0038 §2）。
  同じ値の `Set` は no-op（バイト同一）。
- 検査（変更前）: 番号の範囲外（新しい `NoSuchSection(usize)` か既存の変種。`NoSuchTable(usize)` に合わせる）、`w:sectPrChange` を持つ節は
  `TrackedPropertyChange`、同じ子要素が 2 つある節は `DuplicateProperty`。値はスキーマの型（`ST_TwipsMeasure` は `u32`、
  `ST_SignedTwipsMeasure` は `i32`）が範囲を決めるので、それ以上の範囲検査はしない。
  WML の接頭辞の検査（`NamespaceNotInScope`）は `format_paragraph` と同じ。
- gate: `Operation::Structure`。
- 生成型: `w:pgSz` `w:pgMar` `w:titlePg` を allowlist の `[write]` に足す（`w:sectPr` `w:type` は既にある）。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 節が 1 つの文書と、`insert_section_break` で 3 つにした文書で、各フィールドの `Set` / `Clear` / no-op と、他の節の `w:sectPr` が
  変わらないこと（T2）のテスト。`w:headerReference` などの既存の子と未知の子（`w:docGrid`、拡張）が残るテスト。
- 各拒否の byte-identical テスト。
- python-docx で読めること: `examples/manual_check.rs` に 1 ケース足し、`tests/oracle/phase2_registries.py` に、
  各節の `page_width` / `page_height` / `orientation` / 余白 / `start_type` / `different_first_page_header_footer` を読む検査を足す。
- ADR-0011 に post-acceptance note（「ADR-0038 G4a」: §6 の拡張、節の番号の定義、`format_section`、拒否）。

## 触ってよいファイル
- `crates/ooxml-docx/src/structure.rs`（または新しい `crates/ooxml-docx/src/sections.rs`）、`crates/ooxml-docx/src/format.rs`
  （`Prop` と on/off の planner を共有するのに要る分だけ）、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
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
