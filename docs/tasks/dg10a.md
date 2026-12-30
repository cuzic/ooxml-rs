# ooxml-docx: upstream の形の目次（SDT、スイッチ、空 / 指定エントリ）の挿入

親: #726 G10（前半。見出しからのエントリ生成は dg10b）。dg12（dirty フィールド）と dg2b（段落の作成。dg2a のタブ位置を含む）の後。

## 目的
upstream の `TableOfContents`（`src/file/table-of-contents/table-of-contents.ts`、`field-instruction.ts`、`sdt-properties.ts`）
が書く形を、ooxml-docx の公開 API で本文に挿入できるようにする。ADR-0038 §1b の `fill: "empty"`（`load` で使う）と、
呼び出し側が渡す `cachedEntries`（どちらのモードでも、渡されたとおりに書く）を扱う。
今の `FieldSpec::Toc`（`insert_field.rs`）は 1 段落の中の 5 run で、SDT も複数段落の形も持たない。

## upstream の形（9.21.0。テストで 1 要素ずつ引く）
- `w:sdt` > `w:sdtPr`（`w:alias w:val=<alias>`。alias が空なら書かない。`w:docPartObj` > `w:docPartGallery w:val="Table of Contents"`
  と `w:docPartUnique`）、そして `w:sdtContent`。
- 空の形: 段落 1（run: begin の fldChar、`instrText xml:space="preserve"` の命令、separate の fldChar を 1 つの run に）と、
  段落 2（run: end の fldChar）。begin は `beginDirty` が未指定なら `w:dirty="true"`（`createBeginDirtyWithoutPageNumbers`）、
  `Some(b)` ならその値。
- 命令: `TOC` の後に、`field-instruction.ts` の順でスイッチを足す（`\a \b \c \d \f \h \l \n \o \p \s \t \u \w \x \z`。
  順と引用は同ファイルのとおり）。
- cachedEntries の形（`hasCachedContent`）:
  - エントリごとに 1 段落。pStyle は `stylesWithLevels` で指定されていればそれ、無ければ `TOC<level>`。
  - タブは `clear`（9025 + 1 − (level − 1) × 240）と `right`（9025、leader）。
  - run の中身は title、tab、page。ハイパーリンクで、かつ href があるとき、run の rStyle は `IndexLink` で、
    run を `w:hyperlink w:anchor=<href> w:history="1"` で包む。
  - 最初の段落の先頭に begin / instr / separate の run、最後の段落の末尾に end の run を置く。エントリが 1 つ以下なら、end だけの段落を足す。
  - 細部は `table-of-contents.ts` の `buildCachedContentRun` / `getTabStopsForLevel` を正とし、コメントで行を引く。

## upstream のソース
`docx` 9.21.0 を、リポジトリの外の一時ディレクトリに `git clone --depth 1 --branch 9.21.0 https://github.com/dolanmiu/docx` して読む。
信頼しない入力として読むだけにし、npm install もスクリプトの実行もしない（AGENTS.md の安全規則）。ネットワークが無ければ、PR の Open questions に書いて止める。

## スコープ
- 公開 API（新しいファイル `crates/ooxml-docx/src/toc.rs`）:
  ```rust
  #[derive(Clone, Debug, Default, PartialEq, Eq)]
  pub struct TocSwitches {
      pub caption_label: Option<String>,                 // \a
      pub entries_from_bookmark: Option<String>,         // \b
      pub caption_label_including_numbers: Option<String>, // \c
      pub sequence_and_page_numbers_separator: Option<String>, // \d
      pub tc_field_identifier: Option<String>,           // \f
      pub hyperlink: bool,                                // \h
      pub tc_field_level_range: Option<(u8, u8)>,        // \l
      pub page_numbers_entry_levels_range: Option<(u8, u8)>, // \n
      pub heading_style_range: Option<(u8, u8)>,         // \o
      pub entry_and_page_number_separator: Option<String>, // \p
      pub seq_field_identifier_for_prefix: Option<String>, // \s
      pub styles_with_levels: Vec<(String, u8)>,          // \t
      pub use_applied_paragraph_outline_level: bool,      // \u
      pub preserve_tab_in_entries: bool,                  // \w
      pub preserve_new_line_in_entries: bool,             // \x
      pub hide_tab_and_page_numbers_in_web_view: bool,    // \z
  }
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub struct TocEntry { pub title: String, pub level: u8, pub page: Option<u32>, pub href: Option<String> }
  #[derive(Clone, Debug, PartialEq, Eq)]
  #[non_exhaustive]
  pub enum TocContent { Empty, Cached(Vec<TocEntry>) }   // dg10b adds FromHeadings
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub struct TocSpec { pub alias: String, pub switches: TocSwitches, pub begin_dirty: Option<bool>,
                       pub tab_leader: TabLeader /* dg2a の ST_TabTlc */, pub content: TocContent }
  impl Document {
      /// Inserts a table of contents as docx 9.21.0 writes it, before or after a body paragraph.
      pub fn insert_table_of_contents(&mut self, place: Place, spec: &TocSpec) -> Result<()>;
  }
  ```
  upstream と同じく、スイッチの値は実装の側で文字列にする。範囲は `"1-3"` の形にする。
- 検査（すべて変更の前に行う。拒否は byte-identical）:
  - 文字列の引数は、今の `quote()` と同じ規則（`"` と `\` と制御文字を拒否）。空の文字列は `InvalidValue`。
  - 範囲は 1..=9 で、`first <= last`。`\t` の level は 1..=9 で、スタイル名に `,` を含めない。
  - `TocEntry.title` は XML 1.0 で書ける文字（`map_text`）。`href` はブックマーク名の規則（ADR-0011 の bookmark name 検査）に従う。
    href がブックマークとして存在するかは検査しない（upstream も検査しない。dg10b ではブックマークを同時に作るため）。
  - エントリの段落スタイル: `styles_with_levels` に無い level は、名前が `toc N` のスタイルを `style_ids_by_name` で引く。
    ちょうど 1 つならその id、無ければ `UnknownStyle`、2 つ以上なら `AmbiguousStyle`。upstream は無くても `TOC<N>` と書くが、
    ooxml-docx は未定義のスタイル参照を書かない。base に無い組み込みスタイルは、wasm が先に dg7a の `add_builtin_style` で足す
    （ADR-0038 §4）。`IndexLink` の rStyle は id `IndexLink` のスタイルがあればそれを書き、無ければ rStyle を書かない（upstream は未定義のまま書く。python-docx の読みに差は出ないが、ADR-0038 の JS unit が known-differences に記録する）。
  - 置き場所: 本文（main story）の、body 直下の段落の前か後だけ。表のセル、SDT の中、ほかの story は `UnsupportedContext`。
    `insert_paragraph` と同じく、最後の段落の後に置くとき、body の `w:sectPr` は動かさない（sdt は sectPr の前に入る）。
  - ゲート: `write_gate_for(Operation::Structure)`。TOC フィールドそのものは dg12 と同じ扱いで、updateFields を要らない
    （begin が dirty で結果がエントリかプレースホルダであること）。ただし `begin_dirty: Some(false)` で、かつ opt-in していなければ、
    今の `insert_field` と同じ `StaleFieldRisk` で拒否する。dirty でない TOC は古いキャッシュになるため。
- 原子性: `insert_field` と同じく、main part の XmlDocument を clone し、全部の変更を clone に書いてから `stage_part` を 1 回行う。
- 生成コードの allowlist: `w:docPartObj`、`w:docPartGallery`、`w:docPartUnique` を足して再生成する。重複がないか先に確かめる。
  タブ（`w:tabs` / `w:tab`）は dg2a が入れたものを使う。エントリ段落の pPr と run は dg2b の段落の書き出しを使ってよい。
- ADR-0015 §7 に post-acceptance note「table of contents as docx writes it（ADR-0038 G10, part 1）」を書く。

## 受け入れ条件
- AGENTS.md の完了の定義と `cargo xtask codegen --check`。
- テスト:
  - 空の形とキャッシュ 0 / 1 / 3 件の形を、upstream の `table-of-contents.spec.ts` の期待値（9.21.0）と要素ごとに比べる。
    出典の行をコメントに書く。
  - 全スイッチの命令文字列を 1 つの表で回す。
  - 保存して開き直すと `FieldScan` が `TOC` に分類する（安全側でゲートがかかる）。
  - main part 以外の part は変わらない。main part の挿入点の外の span も変わらない。
  - 拒否（byte-identical）: 各引数の規則、範囲の両端の外、`toc N` が無いとき / 2 つあるとき、セルの中の位置、W1 / W3、
    base に `TOC` があって opt-in していないとき（Structure の W2）、`begin_dirty: Some(false)` で opt-in していないとき。
- 新しい検査ごとに手書きの変異を用意する（例: `\o` の範囲の検査を外す、引数の quote 検査を外す、clear タブの位置の式を変える）。
  テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/toc.rs`（新規）、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/insert_field.rs`（dg12 の
  `pub(crate)` の書き出しを使うための変更だけ）、`crates/ooxml-docx/src/structure.rs`（`Place` の解決を共有するための可視性の変更だけ）
- `crates/ooxml-docx/tests/**`
- `codegen/allowlist/wml.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `docs/adr/0015-docx-phase3-review-features.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
