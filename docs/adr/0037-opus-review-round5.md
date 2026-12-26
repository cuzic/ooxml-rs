# ADR-0037 レビュー（Opus, round 5）

対象: `plan/pptxgenjs-compat-adr` @ `731e08a090288dd536edd1663d6595eee37e3341`（PR #690, draft 5）

PptxGenJS は tag `v4.0.1`（`3c9ec1b6`）の `src/` と `demos/modules/` を読んで確かめた（実行はしていない）。

## 結論（先に）

**収束**（Blocker 0 / Major 0）。round 4 の M1（見出し表のフレーム寸法）と m1・m2 はソースどおりに直った。
draft 5 で M1 に入れた画像の inner shadow は、shape の不正 XML のバグ（`src/gen-xml.ts:528-531`）に当たらない。
画像の経路は `</a:${type}Shdw>` で閉じる（`src/gen-xml.ts:626`）ので、golden は要らず、通常の比較でよい。
残りは Minor 3 件で、どれも M1 の 10 枚の結果は変えない。1 件目は m3 の直しで入った `colW` の換算の誤り。
2 件目と 3 件目は、画像の shadow と `objectName` が実際には検証されない、または上流の暗黙の既定に依存するという穴。
ソースだけでは決めきれない出力の挙動は、末尾の「S1 で確かめる」に挙げた。

## 前ラウンドの解消状況

- M1 解消: `colW` 配列で `w`/`h` が無いときのフレームは「取り込んだ幅の 75 % × 914,400」、グリッドは
  `inch2Emu(colW[i])` になった（`src/gen-objects.ts:877-904`、`src/gen-xml.ts:109, 180, 195`）。条件 2 の数値
  （9,144,000 × 914,400、8,229,600 + 3,044,952）も計算どおり。
- m1 解消: 数値でない `pt` は 1 pt（`src/gen-objects.ts:810`）。§5 の例外として互換表に載せる。
- m2 解消: `objectName`・`rotate`・`shadow` を M1 の `addImage` に入れ、10 枚を保った。出力の表（`gen-objects.ts:404, 456-461`、
  `gen-xml.ts:153-155, 559, 614-627`）はソースと一致する。ただし m2・m3 を参照。
- m3 一部未解消: 長さ 1 の配列と、長さ不一致の拒否は正しい。ただし「100 の閾値なし」は誤り（新しい m1）。

### 画像の inner shadow（coordinator の確認依頼）

shape の経路（`src/gen-xml.ts:528-531`）は、開きタグを `a:${type}Shdw`、閉じタグを固定の `</a:outerShdw>` で書く。
画像の経路（`src/gen-xml.ts:614-627`）は、開きも閉じも `a:${type}Shdw` で書く。そのため `type: 'inner'` でも
well-formed になる。`demo_image` 05 の 3 つの shadow（`none`・`inner`・`outer`、`demo_image.mjs:311, 319, 327`）の上流出力は
そのまま参照に使え、golden は不要。ADR の「correctly closed on pictures」は正しい。

## Findings

### m1（Minor）: `colW` にも閾値がある（`inch2Emu` は 100 を超える値をそのまま返す）
- 根拠: `inch2Emu` は `if (typeof inches === 'number' && inches > 100) return inches`（`src/gen-utils.ts:77`）。
  グリッドの列幅は `inch2Emu(colW[i])`（`src/gen-xml.ts:195`）なので、`colW: [150]` は 150 EMU、`colW: [100]` は 100 inch
  （`> 100` で判定するので、`≥ 100` の `getSmartParseNumber` とは境界が違う）。ADR は「without the 100 threshold, so
  `colW: [150]` means 150 inches」とする。デモの `[9, 3.33]` には影響しないが、この文のままテストを書くと上流と食い違う。
- 修正案: 「`colW` は `inch2Emu` の規則（`> 100` なら EMU のまま、それ以外は inch）」と直し、条件 2 に `100` と `150` を足す。

### m2（Minor）: 画像（と shape）の shadow で、明示した 0 が既定値に置き換わる。色はそのまま書かれる
- 根拠: export は `blur || 8`、`offset || 4`、`angle || 270`、`opacity || 0.75`（`src/gen-xml.ts:617-620`、shape も同じ `:520-524`）。
  そのため `blur: 0`・`offset: 0`・`angle: 0`・`opacity: 0` は既定値になる。`correctShadowOptions` は範囲外の `angle`（0–359 以外）
  と `opacity`（0–1 以外）を警告して既定値に変え（`src/gen-utils.ts:242-263`）、色は `#` を外すだけで
  `<a:srgbClr val="…">` にそのまま書く（`:266-272`、`gen-xml.ts:624`）。scheme 名や小文字は、ほかの色の規則
  （`createColorElement`）を通らない。ADR の表は既定値（8, 4, 270, 0.75）しか書いていない。
- 修正案: contract に「0 は既定値になる（上流どおり）か、拒否する」、「範囲外は拒否（§5）」、「色は 6 桁の hex のみ。scheme 名は拒否」と書く。

### m3（Minor）: `objectName` は意味比較で検証されない
- 根拠: known-differences は「cNvPr ids and names」を丸ごと除外する（ADR 678-679 行）。`demo_image` 01 を M1 に残す理由の
  `objectName` は `p:cNvPr@name` に出る（`src/gen-xml.ts:559`）ので、ダンプの比較では一致も不一致も検出されない。
  既定の名前 `Image N` も、上流の id の不具合とは無関係。
- 修正案: 除外を「cNvPr の id と、呼び出し側が名前を指定していない shape の名前」に狭める。`objectName` を指定した shape の名前は比較する。

## S1 で確かめる（ソースを読むだけでは決めきれない出力の挙動。Major ではない）

1. 見出し表のフレーム（9,144,000 幅）とグリッドの合計（11,274,552）が一致しない表を、LibreOffice と PowerPoint が
   どう描き、保存し直したときにどちらに揃えるか。描画比較の閾値と known difference の要否に効く。
2. `<a:tr h="0">` の行の高さを、両方のレンダラーがどう自動計算するか（行の高さは描画差に出る）。
3. 画像の `sizing`（`contain`/`cover`/`crop`）が書く `a:srcRect` と、python-pptx の `crop_*` の読み取りが一致するか
   （`ImageSizingXml`、`src/gen-xml.ts:599`）。
4. 同じ `shadow` オブジェクトを 2 つの画像や shape に渡したとき、または `write()` を 2 回呼んだときの上流の値。
   export がオプションを書き換えて EMU に変換する（`src/gen-xml.ts:616-619`）ため、2 回目は変換済みの値をさらに変換すると読める。
   ダンプで確かめ、該当するなら known difference にする（デモでは shadow ごとに別のオブジェクトなので M1 の 10 枚は影響しない）。
5. 罫線 `pt` を 1 pt にする規則で、`<a:lnB w="12700">` の描画が上流と一致するか（線の太さは描画の閾値に近い）。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）。収束。Minor と S1 の項目は follow-up か次の draft で扱う。
