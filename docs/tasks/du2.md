# packages/docx: docx 9.21.0 のオブジェクトモデルとオプション正規化（ADR-0038 M1 unit 2）

共通の規則は docs/tasks/du-common.md。pptx の対応物は PR #705（`packages/pptx/src/pptxgenjs/{index,normalize,presets}.mjs`）。

## 目的
新しいパッケージ `packages/docx` に、upstream と同じコンストラクタを持つクラスと、木を du1 の plan v1 に変える
正規化を作る。Wasm はまだ呼ばない（純 JS。node --test で回る）。

## スコープ
- `packages/docx/package.json`（`@ooxml-rs/docx`、`type: module`、license は pptx と同じ。devDependencies は増やさない）。
- `src/docxjs/`: `Document`、`Paragraph`、`TextRun`、`Tab`、`PageBreak`、`HeadingLevel`、`AlignmentType`、
  `UnderlineType`、`convertInchesToTwip`、`convertMillimetersToTwip` と、du1 の plan の範囲のオプション。
  コンストラクタは正規化したオプションを記録するだけ（§1）。契約外は `UNSUPPORTED_OPTION`。
- `normalize.mjs`: `Document` の木 → plan v1（du1 の `plan.schema.json` に合うこと）。upstream の既定値
  （ページ A4 11906×16838、余白 1440、`sections[].properties` の既定、`heading` → `Heading1`…の style id、
  `text` オプションと `children` の関係）を、upstream の `src/file/...:<line>` を引いて再現する。
  universal measure と `LANDSCAPE` の幅・高さの入れ替え（`src/file/document/body/section-properties/...`）。
- `docxjs-option-contracts.mjs`: 互換表（クラスとオプションのパス）。コードから生成し、`--check` で一致を確かめる
  スクリプトとテスト。
- テスト `test/docxjs-model.test.mjs`: 各規則に upstream の行を引いた単体テスト、`UNSUPPORTED_OPTION`、
  plan が schema に合うこと（schema 検証は依存を足さずに、必要な部分だけ手書きでよい）。

## 受け入れ条件
- 受け入れ基準 2（単位変換、LANDSCAPE、色の形 `#` あり/なし/`auto`/不正、数値文字列）と 4 のうち、この unit の範囲。
- ADR-0038 の note「M1 unit du2」。
