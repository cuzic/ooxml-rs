# PR #889 レビュー（Opus, round 1）

対象: loop-m1u11 @ e9e03f03535c3ba6ca59309bc36c74bb3ad1e486

## 結論（先に）
見出しの表の本線（デモの `[[L, R]]` + `{ x: 0.5, y: 0.13, colW: [9, 3.33] }`）は PptxGenJS 4.0.1 と一致し、
共有辺の拒否も owner 決定（2026-12-30）のとおり `INVALID_VALUE` で、ADR の unit 11 note に既知の差として載っている。
ただし、上流と違う結果を `Ok` で書く経路が 2 つある（1 項目の `colW`、表の `x`/`y` の書き出し時の再解釈）。
どちらも §5 fail closed に反する。converged: no。
origin/main とは `crates/ooxml-pptx-wasm/src/{deck,plan}.rs` と `crates/ooxml-pptx-wasm/tests/plan.rs` で衝突する。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 上流 4.0.1 の実物（`pptxgenjs` 4.0.1 の npm パッケージ）で slide1.xml を書かせ、`tableObject` の出力と比べた。
- デモの形: frame 9,144,000 × 914,400、grid 8,229,600 + 3,044,952、`x: 50` → 45,720,000、`x: 150` → 150、
  `colW` 省略で LAYOUT_WIDE 10,972,800 / 5,486,400 × 2、border `pt: "1"` → 12,700、`margin: 3` → 38,100。どれも一致。
- 共有辺: JS は正規化後（`#`・大文字小文字を吸収）に比べて `rows[0][n].options.border[3]` で `INVALID_VALUE`、
  Rust は `…/cells/n/borders/left` で `InvalidPlan`。拒否テストは `refuse` で出力なし・base 不変を確かめている。
- `cargo test -p ooxml-pptx-wasm --all-features --test plan`: 30 passed。`node --test test/pptxgenjs-model.test.mjs`: 47 passed。
- main と比べてテストの削除・弱化はない（テストの diff に削除行なし）。

## Findings

### M1（Major）: 1 項目の `colW` で列が複数のとき、上流と違う frame と grid を `Ok` で書く
- 根拠: 上流は `opt.w = Math.floor(colW[0] * n)`、`colW = null` にして（`src/gen-objects.ts:891-894`）、
  20 テスト（`:906-909`）と書き出し時の `getSmartParseNumber`（`src/gen-xml.ts:138`）を通した幅を frame にし、
  grid は `Math.round(w / n)`（`src/gen-xml.ts:203-210`）。上流 4.0.1 の実出力（LAYOUT_WIDE、2 セル）:
  - `colW: [3.33]` → frame cx 5,486,400、grid 2,743,200 × 2。PR は frame 9,144,000、grid 3,044,952 × 2。
  - `colW: [30]` → frame cx 54,864,000、grid 30 × 2。PR は frame 9,144,000、grid 27,432,000 × 2。
  PR は既知の差の表に「M1 repeats the converted width and keeps the 75% frame」と書いているが、
  §5 の例外は border `pt` だけで、既知の差の他の行はすべて拒否。値を変えて `Ok` にするのは fail closed に反する。
  ADR の「`colW` (m3)」の「that width for every column」も上流と合わない（spec 側の誤り）。
- 修正案: 上流どおり `w = floor(colW[0] * n)` を作って `colW` 省略時と同じ経路（20 テスト → `coordinate` → `round(w / n)`）で
  frame と grid を出すか、`INVALID_VALUE` で拒否する。どちらでも ADR の m3 の文と既知の差の行を直し、上の 2 例をテストにする。

### M2（Major）: 表の `x`/`y` で、書き出し時の 3 回目の `getSmartParseNumber` を再現していない
- 根拠: 上流は add 時に 100 規則（`src/gen-objects.ts:826-827`）と 20 テスト（`:906-907`）を通したあと、
  書き出し時にもう一度 `getSmartParseNumber(options.x)`（`src/gen-xml.ts:136-137`、表も通る）をかける。
  保存値が 100 未満（20〜99 か負）だと、ここでまた inch とみなされる。上流 4.0.1 の実出力:
  - `x: 0.00003` → `a:off x="24688800"`。PR は 27。
  - `x: -1` → `a:off x="-764554857984000000"`（ST_Coordinate の範囲外）。PR は -836,127,360,000 を `Ok` で書く。
  `colW` 省略時の frame 幅では同じ再解釈を `coordinate(width, …)` で入れているのに、`tableCoordinate` には無い。
  ADR § Upstream comparison の「table `x y w h`」の行もこの 3 段目を書いていない。
- 修正案: `tableCoordinate` の結果に `coordinate` をもう一度かけ（範囲外は `INVALID_VALUE`）、上の 2 例と
  `y` の同等例をテストにする。ADR の表の行に 3 段目を追記する（post-acceptance note）。

### m1（Minor）: main の取り込みで plan の型に schemars の JsonSchema が要る
- 根拠: main は plan の型に `#[cfg_attr(test, derive(schemars::JsonSchema))]` を付け、スキーマを生成している
  （「redo the plan schema with schemars」）。PR の `Object`（手書きの `Deserialize`）と `Table` 系の型は
  衝突解消のときにスキーマへ載せる必要がある（`Object` は手書きの `JsonSchema` か `oneOf`）。
- 修正案: 衝突解消で対応し、スキーマのテストに table の例を足す。

### nit
- `border` の項目で `null`/`0` 以外の falsy（`false`、`''`、`undefined`）は `UNSUPPORTED_OPTION`。上流は `type: 'none'` にするが、
  ADR の M1 の契約は `null`/`0` だけなので安全側の拒否。そのままでよい。

## main との衝突
`git merge-tree --write-tree origin/main e9e03f03` で衝突: `crates/ooxml-pptx-wasm/src/deck.rs`、
`crates/ooxml-pptx-wasm/src/plan.rs`、`crates/ooxml-pptx-wasm/tests/plan.rs`。
main 側は m2u2（defineSlideMaster）、m1u10/m1u13/m1u14 の修正、#877（slide number）、plan スキーマの schemars 化。
取り込みは Codex に渡す（m1 を参照）。CI はこの head で走っていない。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）
