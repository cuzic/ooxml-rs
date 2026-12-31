# ooxml-docx-wasm: plan v1 core, inspect and build（ADR-0038 M1 unit 1）

共通の規則は docs/tasks/du-common.md。pptx の対応物は PR #703（`crates/ooxml-pptx-wasm`）。

## 目的
新しい crate `crates/ooxml-docx-wasm` を作り、plan version 1 の芯、その検証、Wasm の 2 つの入口
`inspect(bytes) -> DocInfo` と `build(base, plan) -> bytes`（ADR §1）を入れる。ホストでテストできること。

## スコープ
- workspace に crate を足す（`Cargo.toml` の members）。依存は workspace のものと、pptx-wasm と同じ
  `serde`/`serde_json`/`serde_path_to_error`/`sha2`/`wasm-bindgen`（wasm32 のときだけ）。
- 空の base: `spikes/0038-docxjs/blank-base/{blank.docx,NOTICE.md}` を `crates/ooxml-docx-wasm/blank/` に移し
  （spike 側は README 1 行で移動先を書く）、`include_bytes!` で読む。`build(None, plan)` は
  `Document::from_bytes(blank)` から始める（G1）。
- plan v1 の芯（ADR §1 の sketch の部分集合）:
  `version`、`base { sha256 }`、`created`、`props`（title/subject/creator/keywords/description/lastModifiedBy、G1 の doc props）、
  `sections[]`（この unit は 1 つだけ。`page { w, h, orient, margin }`、`type`、`titlePage`）、
  `blocks[]` のうち `paragraph`（`style`、`pPr` は `jc`・`spacing`・`ind`・`keepNext`・`keepLines`・`pageBreakBefore`）と
  `inlines` の `run`（`text` と `rPr` の `b`/`i`/`u`/`strike`/`color`/`sz`/`font`/`highlight`）・`break`・`tab`。
  ほかのフィールドと `kind` は `UnsupportedInUnit` で拒否。
- 検証（変更の前に全部）: `InvalidPlan`、`UnsupportedVersion`、`ValueOutOfRange`（両側の境界）、`InvalidXmlChar`、
  `PlanTooLarge`（pptx と同じ暫定値。`shortcut:` コメント）、`BaseMismatch`、`UnsupportedInUnit`。
  apply 中の ooxml-docx のエラーは `kind()` をコードにする。
- `inspect`: sha256、スタイル（id・種類・名前）、numbering の id、最後の節のページ設定とヘッダー/フッターの種類、
  bookmark 名、脚注数、書き込みゲート（ADR §1 の DocInfo）。
- `created` を core.xml の created/modified に書く（受け入れ基準 11）。
- JSON Schema を Rust の型から生成し、`crates/ooxml-docx-wasm/plan.schema.json` にコミット。`--check` 相当のテスト
  （生成結果とファイルが一致）を付ける。生成手段は pptx-wasm に倣う（無ければ schemars を足してよい）。
- Wasm の size を `cargo build --release --target wasm32-unknown-unknown -p ooxml-docx-wasm` で測り
  （raw と gzip）、ADR の note に書く（S1 の 5 番の残り）。

## 受け入れ条件
- テスト: 空の plan（段落なし）が blank と同じ part 構成を返す。段落と run の各フィールドが python-docx 無しでも
  XML で確かめられる。拒否の各コードに「出力なし・base 不変」のテスト。同じ plan を 2 回 build して同一バイト。
  `SystemTime::now` が src に無いことを grep するテスト。
- `cargo build -p ooxml-docx-wasm --target wasm32-unknown-unknown` が通る（PR 本文に書く。verify には含まない）。
- ADR-0038 の note「M1 unit du1（plan core）」。
