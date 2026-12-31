# PR #903 レビュー（Opus, round 1）

対象: loop-m1u12 @ 7ba5cdbb6d43fad41302e77d17c99e2788a629f1

## 結論（先に）
SVG の安全性（DTD・外部参照・script・`data:` の拒否が Rust で起き、出力なし・base 不変）は、スライドとレイアウトの両経路でプローブで確かめて問題なかった。
ただし main 取り込みのマージコミット 7ba5cdbb が、新しい公開 API `LayoutMut::add_picture_with_options` と、レイアウト背景の SVG 拒否を
テストも ADR の記録もなしに足している（M1）。sizing の `crop` は upstream と演算順序が違い、実在の値で `a:srcRect` が 1 ずれる（M2）。
converged: no。

## 前ラウンドの解消状況
初回ラウンド（PR 作成前のループ内レビューの P2「crop の演算順序」は未修正のまま残っている。M2）。

## Findings

### M1（Major）: マージ 7ba5cdbb が足した公開 API とレイアウト経路の拒否にテストが無い
- 根拠:
  - `crates/ooxml-pptx/src/write/layout.rs:181` の `pub fn LayoutMut::add_picture_with_options` は新しい公開 API。
    ooxml-pptx 側のテストが無く、ADR-0012 / ADR-0037 のどの note にも記録が無い（AGENTS.md「新しい公開 API は ADR の note か PR 本文に記録」）。
    タスク仕様（docs/tasks/m1u12.md「共通」）は「足りない API があれば実装せず Open questions に書いて止める」で、マージの衝突解消で API を足したことも PR 本文に無い。
  - `crates/ooxml-pptx-wasm/src/deck.rs:775` のレイアウト背景の SVG 拒否（`UnsupportedImage` at `/layouts/i/background/image/media`）は新しい拒否だが、
    `Err ⇒ 出力なし・base 不変` のテストが無い（AGENTS.md「新しい拒否には必ずこのテスト」）。この腕を消してもどのテストも落ちない。
  - レイアウト上の svg/crop/rounding 画像（`create_layouts` → `Canvas::Layout` → `add_picture_with_options`、deck.rs:386）も Rust・JS（`defineSlideMaster` の `image` は `imageObject` を通り SVG を許す）のどちらでもテストされていない。
  - 一時プローブ（コミットしていない）で現状の挙動は正しいことを確認した: `layouts[0].objects` の svg 画像は
    `slideLayout12.xml` に `asvg:svgBlip`・`a:srcRect l="1000"`・`prst="ellipse"` を書き、rels は png と svg の 2 本。
    DTD+外部実体の SVG と `data:` href の SVG は `UnsupportedImage` at `/layouts/0/objects/0/svg`、レイアウト背景の SVG は
    `UnsupportedImage` at `/layouts/0/background/image/media` で、base 付きの build でも base は不変。
- 修正案: `tests/media.rs` に上の 3 ケース（レイアウトの svg 画像の書き出し、レイアウトの SVG 拒否 2 種、レイアウト背景の SVG 拒否）を `refuse` で足し、
  ooxml-pptx に `LayoutMut::add_picture_with_options` の単体テスト（svg+crop+ellipse の書き出しと、拒否時のバイト同一）を足し、
  ADR-0037 の unit 12 note（または ADR-0012 の note）に新 API を記録する。JS にも `defineSlideMaster({ objects: [{ image: { data: svg } }] })` の 1 ケースを足す。

### M2（Major）: sizing `crop` の丸めが upstream と 1 ずれる（ADR note の「verbatim」に反する）
- 根拠: `packages/pptx/src/pptxgenjs/normalize.mjs:290` は `Math.round(1e5 * a / b)`、upstream は
  `Math.round(1e5 * (l / imgSize.w))`（PptxGenJS 4.0.1 `src/gen-xml.ts:72-75`）。浮動小数の演算順序で結果が変わる。
  例: `w: 3.2, sizing: { type: 'crop', x: 0.23, w: … }`（EMU で a=210312, b=2926080）→ ours `l="7188"`、upstream `l="7187"`。
  ループ内レビュー（codex P2）が既に指摘していたが未修正。`Ok` で黙って upstream と違う XML を書く。
- 修正案: `pct = (a, b) => Math.round(1e5 * (a / b))` にし、上の値で `l === 7187` を確かめるテストを足す。

### m1（Minor）: path 指定の SVG のフォールバックが upstream と違うが既知の差に無い
- 根拠: upstream では path の SVG の PNG rel は `data` が空なので STEP 4 で path から読まれ（`src/gen-media.ts:33-35`）、
  STEP 5 の `rel.isSvgPng && rel.data`（`:139`）は同期的に評価されるため通常は対象外になる。結果は `.png` part に SVG のバイトが入る（Node でも IMG_BROKEN にならない）。
  ours は path の SVG にも IMG_BROKEN／ラスタライズを入れる（より正しいが差）。ADR-0037 unit 12 note の Known differences に無い。
- 修正案: Known differences に 1 行足す（挙動は今のままでよい）。

### m2（Minor）: cover/contain の極端な比で丸め後の対辺が 100000 になり、呼び出し時でなく BUILD で落ちる
- 根拠: normalize.mjs:296-303 は各辺を `Math.round` するので、`dim.w / width < 1e-5`（例: 画像 1×1 in、box 幅 1 EMU）で `l = r = 50000`。
  JS は負値だけを呼び出し時に拒否し（:306）、この場合は Rust の `ValueOutOfRange` at `…/crop`（deck.rs `validate_picture`）が BUILD 時に出る。fail closed なので Minor。
- 修正案: :306 で `l + r >= 1e5 || t + b >= 1e5` も `UNSUPPORTED_OPTION`（または `INVALID_VALUE`）にする。

### n1（nit）: ラスタライズのゼロ寸法判定が upstream より厳しい
- 根拠: `packages/pptx/src/pptxgenjs/media.mjs:105` は片方が 0 でも拒否、upstream は `image.width + image.height === 0` のときだけ（`src/gen-media.ts:166`）。
  ADR note は挙動として書いているが Known differences には無い。
- 修正案: Known differences に含める。

## その他の確認
- `has_data_reference`（deck.rs:146）と ooxml-pptx の `validate_svg`（picture.rs:332）は同じ roxmltree 解析・同じ属性名判定・同じ先頭 5 文字判定なので、
  NBSP 先頭などで片方だけを抜ける入力は無い。DTD は roxmltree の既定で解析失敗 → ooxml-pptx が拒否。
- ラスタライズは 1 回目の build（IMG_BROKEN）が Rust の SVG 検査を通った後だけ（index.mjs:528-535）で、owner 決定どおり。
- cover/contain の式は upstream（gen-xml.ts:47-66）と分岐・演算順序とも一致。
- `cargo test -p ooxml-pptx-wasm` は手元で全件緑。CI の Rust と python-pptx ジョブはレビュー時点で pending（ooxml-pptx に触れているので python-pptx オラクルの緑が必要）。
- 干渉: open PR #905（m2u1 addTable）も `crates/ooxml-pptx-wasm/src/deck.rs` に触る。後にマージする側で取り込みが要る。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）
