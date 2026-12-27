# ooxml-docx: RunFormat と ParagraphFormat の拡張（caps・罫線・網掛け・タブ位置・アウトラインほか）

親: #726 G2（前半）。後半の dg2b（runs から段落を作る）はこれに依存する。dg3b（表の罫線・網掛け）も `Border` / `Shading` を使う。

## 目的
docx 9.21.0 の `TextRun` / `Paragraph` の M1 オプションを書けるように、`format.rs` の `RunFormat` と `ParagraphFormat`
（ADR-0007 §4）に足りない property を足す。既存の `format_run` / `format_paragraph_runs` / `format_paragraph` / `add_style`
（`StyleSpec.run` / `.paragraph`）がそのまま新しい property を扱う。

## スコープ
- 共有の値型を `format.rs` に足し、`lib.rs` から公開する:
  - `Border { style: BorderStyle, size: u8 /* w:sz, 1/8 pt */, space: u32 /* w:space, pt */, color: Color }`
    （`CT_Border`。`w:themeColor` などは書かない）。`BorderStyle` は既存の `lexical_enum!` で、ECMA-376 `ST_Border` の
    線種（`nil` `none` `single` `thick` `double` `dotted` `dashed` `dotDash` `dotDotDash` `triple` `thinThickSmallGap` …
    `threeDEmboss` `threeDEngrave` `outset` `inset` `dashSmallGap` `dashDotStroked` `wave` `doubleWave`）。絵柄罫線（art border）は入れない。
  - `Shading { pattern: ShadingPattern, color: Color, fill: Color }`（`CT_Shd` の `w:val` `w:color` `w:fill`）。
    `ShadingPattern` は `ST_Shd` の全値（`nil` `clear` `solid` `horzStripe` … `pct5`–`pct95`）。
  - `TabStop { kind: TabKind, position: i32 /* twips */, leader: Option<TabLeader> }`、`TabKind` は `ST_TabJc`
    （`clear` `start` `center` `end` `decimal` `bar` `num` `left` `right`）、`TabLeader` は `ST_TabTlc`。
  - `ParagraphBorders { top, left, bottom, right, between, bar: Option<Border> }`。
  - `Lang { val: Option<String>, east_asia: Option<String>, bidi: Option<String> }`（`w:lang` の 3 属性）。
- `RunFormat` に足す（すべて `Prop<_>`、既存の書き方どおり `Keep` / `Set` / `Clear`）:
  `caps`（`w:caps`）、`small_caps`（`w:smallCaps`）、`double_strike`（`w:dstrike`）、`char_spacing: Prop<i32>`
  （`w:spacing/@w:val`、twips）、`kern: Prop<HalfPoints>`（`w:kern`）、`lang: Prop<Lang>`、`border: Prop<Border>`（`w:bdr`）、
  `shading: Prop<Shading>`（`w:shd`）。
- `ParagraphFormat` に足す: `page_break_before`（`w:pageBreakBefore`）、`widow_control`（`w:widowControl`）、`bidi`（`w:bidi`）
  の on/off、`outline_level: Prop<u8>`（`w:outlineLvl`）、`borders: Prop<ParagraphBorders>`（`w:pBdr`）、
  `shading: Prop<Shading>`（`w:shd`）、`tabs: Prop<Vec<TabStop>>`（`w:tabs`）。
- 子要素を持つ `w:pBdr` と `w:tabs` の `Set` は、その要素の中身を与えた値で**置き換える**（既存の子を消して書き直す）。
  `Clear` は要素を消す。既存の値と同じ `Set` は no-op（バイト同一）。今の `PropPlan` は属性の書き換えしか表さないので、
  要素の置き換えを表す計画を足す（dry run → 書き込みの順序は今と同じ）。
- `w:lang` / `w:bdr` / `w:shd` の `Set` は、書かない属性（`w:themeColor` `w:themeFill` など、その値を上書きする属性）を消す
  （`color` が `w:themeColor` を消すのと同じ規則）。
- 範囲の検査はスキーマの型どおり（Rust の型で表せるものは型で）: `outline_level` は `u8`、`kern` は `HalfPoints`、`char_spacing` と
  `TabStop.position` は `i32`。`CT_Tabs` は `w:tab` を 1 つ以上要るので、`tabs: Set(vec![])` は `InvalidValue`（消すのは `Clear`）。
  `Lang` の値は `InvalidXmlChar` の検査だけ。
- 生成型: `w:caps` `w:smallCaps` `w:dstrike` `w:spacing`（rPr の `CT_SignedTwipsMeasure`）`w:kern` `w:lang` `w:bdr` `w:shd`
  `w:pageBreakBefore` `w:widowControl` `w:bidi` `w:outlineLvl` `w:pBdr`（と `top` `left` `bottom` `right` `between` `bar`）
  `w:tabs` `w:tab`（`CT_TabStop`）を allowlist の `[write]` に足して再生成する。
- `effective.rs`（実効値の読み出し）には足さない（スコープ外）。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 新しい property ごとに: 無い状態からの `Set`、既存値の上書き、`Clear`、同じ値の `Set` が no-op（バイト同一）のテスト。
  子要素の順序（`w:rPr` / `w:pPr` のスキーマ順）がテストで確かめられていること（T6 と同じ考え方）。
- `add_style` で新しい property を持つスタイルを作るテスト（`w:style/w:rPr`・`w:pPr` に書かれる）。
- 拒否（空の `tabs`、XML に書けない文字、既存の `DuplicateProperty` が新しい要素でも効くこと）ごとに byte-identical テスト。
- ADR-0007 に post-acceptance note（「ADR-0038 G2a」: 足した property、置き換えの意味、拒否）。

## 触ってよいファイル
- `crates/ooxml-docx/src/format.rs`、`crates/ooxml-docx/src/styles.rs`（`add_style` が新しい property を通すのに要る分だけ）、
  `crates/ooxml-docx/src/replace.rs`・`crates/ooxml-docx/src/effective.rs`（`RunFormat` の新しいフィールドでコンパイルが通るのに要る分だけ）、
  `crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`
- `codegen/allowlist/wml.toml`、`codegen/overrides.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `bindings/python/src/errors.rs`（新しい Error 変種を足したときだけ）
- `docs/adr/0007-docx-phase1-template-filling.md`

## 決定（Claude、2026-12-27。worker は変えない）
- G2 の列挙以外の `TextRun` オプション（`rightToLeft`、`emboss` / `imprint`、`vanish`、`scale`、`position`、`emphasisMark`、
  `underline.color`）はこの単位では足さない。M1 の契約外とし、JS 側で `UNSUPPORTED_OPTION` にする。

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
