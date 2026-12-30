# PR #809 レビュー（Opus, round 1）

対象: loop-m1u8 @ 4a6a515786f3587faa58b483bc2bc45a4ddd9e02

## 結論（先に）
単位換算（pt→EMU、度→60000 分の 1 度、rectRadius の adj）、Rust 側の範囲（`ST_Angle` i32、`ST_PositiveFixedAngle`、
`ST_PositiveCoordinate`、`ST_PositiveFixedPercentage`）、`a:spPr` の子の順序（xfrm → prstGeom → fill → ln → effectLst）、
`Err` で出力なし、テストの変異感度はどれも良い。ただし ADR の「Shadow values」規則が前提にしている
`correctShadowOptions` は上流の **addShape では呼ばれない**ため、addShape の shadow `angle` の丸めが上流と黙って食い違う（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
初回。

## Findings

### M1（Major）: addShape の shadow angle を先に整数へ丸めており、上流 addShape の出力と黙って食い違う
- 根拠: 上流 v4.0.1 で `correctShadowOptions` を呼ぶのは chart（`src/gen-objects.ts:275`）、addImage（`:461`）、
  addText の `cleanOpts`（`:1099`）だけで、`addShapeDefinition`（`:669-`）は呼ばない（`grep -rn correctShadowOptions src/`）。
  addShape の shadow は `src/gen-xml.ts:523` の `Math.round((angle || 270) * 60000)` だけを通る。
  したがって上流 addShape は `angle: 45.5` → `dir="2730000"`、`angle: 0.4` → `dir="24000"`（右向き）を書く。
  この PR は `normalize.mjs` の `shadow()` で `(Math.round(angle) || 270) * 60000` を両 API に使うため、
  addShape で 45.5 → 2760000、0.4 → 16200000（270°、上向き）になる。後者は影の向きが変わる。
  `pptxgenjs-model.test.mjs` の「shadow defaults, explicit values and falsy substitution」は addShape で
  0.4 → 16200000、90.5 → 5460000 を固定しており、上流と逆の挙動をテストで固めている。
  ADR-0037 § Milestones「Shadow values (round 5 m2)」の「for pictures and shapes alike」「rounds angle」は addShape については事実誤り。
- 修正案: addShape だけ `direction = Math.round((angle || 270) * 60000)`（先に丸めない）にし、addText と addImage は今のままにする。
  0–359 の範囲拒否は §5 の拒否として両方に残してよい。テストの addShape 側の期待値を上流に合わせ、addText で 0.4 → 270 を確かめるケースを足す。
  ADR の unit 8 note に「addShape は `correctShadowOptions` を通らない（丸めない、`#` も外さない）。
  ours は `#` を外す・範囲外を拒否する」を既知の差として書き、Shadow values 節の「shapes alike」に注を付ける。

### m1（Minor）: 上流の inner shadow（shape/text）は壊れた XML を書くことが既知の差に無い
- 根拠: `src/gen-xml.ts:528,531` は `<a:innerShdw …>` を開いて `</a:outerShdw>` で閉じる（画像の `:626` は正しく閉じる）。
  ours は正しい `a:innerShdw` を書く（プローブで確認）。挙動は良いが、ADR の「Known differences」に無い。
- 修正案: unit 8 note の既知の差に 1 文足す。

### m2（Minor）: ADR note の「negative … `rectRadius`/`rotate`」が実装と食い違う
- 根拠: 負の `rotate`（-90 → -5400000）は受け入れて書く（テスト `rotate, flipH and flipV` も -90 を受ける）。
  拒否するのは負の `rectRadius` だけ。上流も負の rotate をそのまま書くので実装が正しく、文書が誤り（Codex レビュー P3 と同じ）。
- 修正案: 「negative」を rectRadius に限る書き方にする。

### m3（Minor）: plan の `geometry.adj` で同じ名前が重複すると後勝ちで黙って上書きされる
- 根拠: `[["adj",1],["adj",2]]` で `<a:gd name="adj" fmla="val 2"/>` が出る（プローブ）。JS は常に 1 組しか出さないので
  raw plan のみの経路。`set_adjustment` は呼ぶたびに文書を clone する。
- 修正案: deck の検証段で重複名を `InvalidPlan`（2 つ目の `geometry/adj/N`）で拒否し、テストを 1 つ足す（Codex レビュー P2 と同じ）。

## 確認したこと（問題なし）
- rectRadius: `rectRadius × 914400 × 100000 / min(cx, cy)` を丸め（`src/gen-xml.ts:489-490` と一致）。`w: 0` は Infinity で拒否、
  `1e-12` は `val 0`（上流と同じ）。JS の `adjPresets` は Rust の `PRESET_ADJUSTMENTS` から `adj` を持つものと一致
  （差は `foldedCorner` だけで、上流名 `folderCorner` は拒否のままなので到達しない）。`star5` では `hf`/`vf` も既定値で補完される。
- rotate: `convertRotationDegrees`（`src/gen-utils.ts:97-99`）と同じ一回の −360 補正。丸めて 0 になると plan は `rot: 0` だが
  Rust は `rot` 属性を書かない（ADR の記述どおり）。`-0` は何も書かない。
- flip: `false` は記録せず、Rust も書かない。placeholder への rot/flip/shadow は `UnsupportedInUnit`。
- shadow: blur/offset の pt→EMU（12,700）、alpha = round(opacity × 100000)、falsy は既定値 8/4/270/0.75（`src/gen-xml.ts:521-524`）、
  `type: 'none'` でも値を検証してから省く、`shadow: null`/`{}`/scheme 色/`#12345` は拒否。outer は `algn="bl" rotWithShape="0"`
  （`sx sy kx ky` は既定値なので省略で同じ）。`{"outer","inner"}` 両方や色の余分なキーは `InvalidPlan`。
- `a:spPr` の順序はプローブで xfrm → prstGeom → solidFill → ln（solidFill → prstDash → headEnd → tailEnd）→ effectLst。
- `UnknownAdjustment` は base つきの build でも出力なし（`Err` ⇒ 出力なし）。
- 手書き変異: JS 9 個（angle の既定値、−360 補正、min→max、angle 範囲、adjPresets 検査、text line の bare 判定、NaN の扱い、`#` 除去など）と
  Rust 2 個（tailEnd を落とす、`FixedAngle` 上限 +1）はすべてテストで落ちた。
- 手元: `cargo test -p ooxml-pptx-wasm --all-features --test plan`（25 pass）、`node --test packages/pptx/test/pptxgenjs-model.test.mjs`（43 pass）。
  e2e（wasm ビルドと python-pptx）と clippy は CI に任せた。

## main の取り込みで気をつけること
衝突は `deck.rs`（import）、`plan.rs`（`check_json` の配列許可）、ADR-0037（note の追記位置）、`pptxgenjs-option-contracts.mjs`、
`pptxgenjs-model.test.mjs`。
- `check_json`: main の `tabStops` と、この PR の `adj` と adj の組（親が `adj` の配列）の両方を残す。
- model test の addText 拒否リスト: main は `bullet` を、この PR は `shadow` を外した。両方を外した
  `['lang', 'strike', 'isTextBox', 'constructor']` にする（どちらかを残すとテストが落ちる）。
- contracts: `line` の拡張と `shadow` に加えて main の `bullet`/`tabStop` を残す。
- ADR: main の unit 7 note の後に unit 8 note を置く。
- e2e の同期拒否プローブを `rotate` から `hyperlink` に変えたが、#808（hyperlink）が先に入るとまた壊れる。
  M1 では入らない option（例: `glow`）に変えておくとよい。model test の addShape 拒否リスト `['hyperlink']` も同様に #808 と衝突する。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
