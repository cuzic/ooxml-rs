# ooxml-docx: 独自の番号定義（abstractNum の各レベル）と、レベルごとの開始番号を持つ w:num

親: #726 G6。依存なし（レベルの `w:pPr` / `w:rPr` は、その時点の `ParagraphFormat` / `RunFormat` が持つ property を書く。
dg2a が先に入れば、その property も書ける）。dg4b が `NumberFormat` を使う。

## 目的
今の `create_list` は固定の 2 テンプレート（`ListTemplate::Bullet` / `Decimal`）と、override の無い `w:num` 1 つしか作れない。
docx 9.21.0 の `numbering.config[].levels`（`level` / `format` / `text` / `start` / `alignment` / `suffix` / `isLegalNumberingStyle` /
`style.paragraph` / `style.run`）と、`instance` / `restart` が作る「同じ abstractNum の別の `w:num`、レベルごとの `startOverride`」
（upstream `src/file/numbering/numbering.ts:404-447`、ADR-0038 plan の `abstractNums` / `nums`）を作れるようにする。
段落への適用は既存の `apply_list(para, num, level)` を使う。

## スコープ
- `numbering.rs` に公開型と API を足す:
  ```rust
  pub type AbstractNumId = u32;
  pub enum NumberFormat { … }                 // ST_NumberFormat の全値（reference/ の XSD から。`custom` と w:format 属性は入れない）
  pub enum LevelSuffix { Tab, Space, Nothing } // w:suff
  pub struct LevelSpec { pub level: u8, pub format: NumberFormat, pub text: String /* w:lvlText */, pub start: Option<u32>,
                         pub alignment: Option<Alignment> /* w:lvlJc、format.rs の既存の Alignment */, pub suffix: Option<LevelSuffix>,
                         pub is_legal: bool /* w:isLgl */, pub paragraph: ParagraphFormat, pub run: RunFormat }
  pub fn add_abstract_numbering(&mut self, levels: &[LevelSpec]) -> Result<AbstractNumId>;
  pub fn add_numbering_instance(&mut self, abstract_num: AbstractNumId, start_overrides: &[(u8, u32)]) -> Result<NumId>;
  ```
- `add_abstract_numbering`: 新しい `w:abstractNum`（`abstractNumId` = 最大 + 1、`create_list` と同じ範囲の走査 `used_numbering`）、
  `w:multiLevelType w:val="hybridMultilevel"`（`create_list` と同じ）、`w:nsid`、与えたレベルだけを `ilvl` の昇順に `w:lvl` で書く。
  各 `w:lvl` の子は `w:start`（`Some` のとき）`w:numFmt` `w:suff` `w:lvlText` `w:lvlJc` `w:isLgl`（true のとき）`w:pPr` `w:rPr` を、
  生成型の slot 順で書く。`w:pPr` / `w:rPr` の中身は `format.rs` の planner を空の容器に使って作る（`Keep` / `Clear` は何も書かない。
  何も書くものが無ければ容器も書かない）。numbering part が無ければ `create_list` と同じ手順で作る（その手順を関数に切り出して共有する）。
- **`w:nsid` は決定的に作る**（ADR-0038 受け入れ基準 11）。`create_list` の `RandomState` は使わない。既存の nsid と重ならない値を、
  文書の内容と呼び出し列だけで決まる方法で選ぶ（方法は worker が決めてよい。`create_list` 自身は変えない）。
- `add_numbering_instance`: その `abstractNumId` を持つ `w:abstractNum` が numbering part にあること（無ければ `InvalidNumbering` か
  新しい変種、`UnknownNumId` に合わせる）。新しい `w:num`（`numId` = 最大 + 1、`append_num` を使う）に、`start_overrides` の各
  `(ilvl, start)` について `w:lvlOverride w:ilvl/w:startOverride w:val` を `ilvl` の昇順で書く。既存の（読み込んだ文書の）abstractNum も対象にできる。
- 検査（すべて変更前、`InvalidValue`）: `levels` が空、`level` が 0..=8 の外（既存の `check_level`）、同じ `level` が 2 回、
  `start` / override の値が `i32::MAX` 超（`restart_list` と同じ）、override の `ilvl` の重複、`text` の `%n` の `n` が 1..=9 の外、
  `text` に XML に書けない文字（`InvalidXmlChar`）。
- gate: どちらも `Operation::Structure`（`create_list` と同じ）。
- 生成型: `w:suff`（`CT_LevelSuffix`）`w:isLgl`（`CT_OnOff`）と、`w:lvl` の `w:rPr`（`CT_RPr`）を `[write]` に足す。
  `w:lvl` の `w:pPr` は `create_list` が既に書いている型を使う。

## 受け入れ条件
- AGENTS.md の完了の定義。
- 3 レベル（decimal `%1.`、lowerLetter `%2)`、bullet）で `w:pPr` の字下げと `w:rPr` のフォントを持つ定義を作り、2 つの instance
  （override なし、レベル 0 と 1 に override）を作って `apply_list` で段落に付け、読み戻すテスト。numbering part が無い文書でも作れるテスト。
- 同じ文書に同じ呼び出し列を 2 回適用して `to_bytes()` が同一であるテスト（nsid の決定性）。既存の nsid と重ならないテスト。
- 読み込んだ文書の既存の abstractNum に instance を作るテスト。
- 各拒否の byte-identical テスト。T2（numbering part の既存の要素の span が変わらない）のテスト。
- python-docx は番号の定義を読まないので、raw XML の読み戻しで確かめる。
- ADR-0011 に post-acceptance note（「ADR-0038 G6」: §5a の拡張、2 つの API、nsid の決め方、拒否）。

## 触ってよいファイル
- `crates/ooxml-docx/src/numbering.rs`、`crates/ooxml-docx/src/format.rs`（空の容器に planner を使うのに要る分だけ）、
  `crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/error.rs`
- `crates/ooxml-docx/tests/**`
- `codegen/allowlist/wml.toml`、`codegen/overrides.toml`、`codegen/report.txt`、`crates/ooxml-schema/src/generated/**`
- `bindings/python/src/errors.rs`（新しい Error 変種を足したときだけ）
- `docs/adr/0011-docx-phase2-structure.md`

## 決定（Claude、2026-12-27。worker は変えない）
- `create_list` の nsid の作り方は変えない（既存の出力を変えない）。新しい API だけ決定的にする。
- `w:lvlRestart`、`w:lvlPicBulletId`、`w:legacy` は M1 の契約外。この単位では書かない。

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
