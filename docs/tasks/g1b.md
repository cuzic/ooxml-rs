# g1b: ooxml-pptx: 画像の SVG（asvg:svgBlip + PNG フォールバック）、crop（srcRect）、角丸

親: #676 G1b。

## 目的
PptxGenJS の `addImage({ svg, sizing, rounding })` の土台を ooxml-pptx に入れる。

## スコープ
- `add_picture` の SVG 版（名前は既存の命名に合わせる）: SVG 本体と PNG フォールバックの 2 つの media part、`a:blip` の
  `a:extLst` に `asvg:svgBlip r:embed`。DTD を含む SVG と外部参照（`href` が `data:` 以外、`<style>` の `url(...)`/`@import`、
  `style` 属性の `url(...)`）は拒否（ADR-0037 §2 の round 2 m5 と round 1 nit1）。拒否は byte-identical。
- picture の crop: `a:srcRect l t r b`（1000 分の 1 %）。範囲と合計の検査。
- 角丸: picture の `a:prstGeom prst="roundRect"`（upstream の `rounding: true` は `ellipse`、`src/gen-xml.ts` を確認して、
  必要な形を選べる API にする）。
- 生成コードの allowlist が要れば `codegen/allowlist/*.toml` を直して再生成。ADR-0012 に post-acceptance note。

## 受け入れ条件
- AGENTS.md の完了の定義。python-pptx オラクルは CI。SVG の各拒否に byte-identical テスト。PowerPoint での確認は owner-inbox 3。
