# PR #905 レビュー（Opus, round 1）

対象: loop-m2u1 @ c1c46eb2d2edd1aa37accf39a0dfff3a8790f0b3

## 結論（先に）
Rust 側（`Table::visit` による span の検証と適用、`set_cell_edge` による独立した辺の書き込み、上限の検査、
拒否時の base 不変）は正しく動いた。上流の ISSUE#36 にある rowspan と colspan の例（A0 rowspan=3、B1 rowspan=2、
C1 colspan=2）も妥当な `rowSpan`/`gridSpan`/`vMerge`/`hMerge` の格子になる。
一方で JS の正規化に、記録されていない上流との差が 2 つある。run の段落分けと、数値 0 のセル本文である。
どちらも `Ok` のまま、上流と違う出力を黙って書く。converged: no。

## 前ラウンドの解消状況
初回（前ラウンドなし）。

## Findings

### M1（Major）: 表の run 配列の段落分けが上流とも addText とも違う
- 根拠: `packages/pptx/src/pptxgenjs/normalize.mjs:633-635` は、「解決後の align（セルの既定を含む）が前の段落と違えば新しい段落」と判定している。
  上流 `src/gen-xml.ts:1229-1235` の判定は 2 段で、`textObj.options.align || opts.align` が truthy のときだけ、
  **生の** `options.align` を直前の item と比べる。この repo の addText（`normalize.mjs:1008-1009`、`if (align && previous !== r.align)`）は上流どおりに実装している。プローブの結果:
  - `[{text:'a',options:{align:'left'}},{text:'b',options:{bold:true}}]`（セルの align なし）は、表では
    `[["l",["a"]],[null,["b"]]]` の 2 段落になる。上流は 1 段落。同じ入力の addText は `[["l",["a","b"]]]` になる。
  - セルが `align:'center'` で、run が `[{text:'a',options:{align:'center'}},{text:'b',options:{bold:true}}]` の場合、表は 1 段落になる。
    上流は `'b'` の生の align（undefined）と `'center'` を比べるので 2 段落になる。
    なお、options の無い item は上流でセルの `opts` そのものを options に受け取る（`gen-xml.ts:1205`）。
  ADR-0037 の M2 unit 1 の note には、この差の記録が無い。
- 修正案: addText と同じ `previous`/`r.align` 方式に揃える。options の無い item は、セル（表）の align を生の値として持つものとして扱う。
  上の 2 ケースを model テストに足す。

### M2（Major）: `{ text: 0 }` と run の `{ text: 0 }` が "0" を書く（上流は空）
- 根拠: `normalize.mjs:622-627` は `Number.isFinite(raw)` を受けて `String(raw)` にする。上流 `src/gen-objects.ts:782-785` の
  `else if (cell.text)` は 0 を偽として扱い、セル本文を `''` のままにする。STEP 5（`:928`）は `''` に対して何もしない。
  run の `{text:0}` も `gen-xml.ts:1202`（`if (!itext.text) itext.text = ''`）で空になる。プレーンなセル `0` だけは上流でも "0" になる。
  プローブでは、表の `[[{text:0}]]` と `[[{text:[{text:0}]}]]` が、どちらも `runs:[{text:"0"}]` になった。
  addText では M1 unit 9 で「numeric zero は上流どおり落とす」と決めていて、ADR の M2 unit 1 の note にもこの差の記録が無い。
  数値の表では 0 のセルはよくあるので、黙って出力が違う影響は大きい。
- 修正案: 上流に合わせて、オブジェクトセルと run の 0 を空にする（リンク付きの空 run を残す規則はそのまま）。
  "0" を書く方を選ぶ場合は、ADR に既知の差として記録する。どちらの場合もテストを足す。

### m1（Minor）: リンク付きの run がセルや表の color を継承する
- 根拠: 上流 `gen-xml.ts:1292` は、hyperlink を持つ run に親の `color` を継承させない。そのため上流は色を書かず、テーマのハイパーリンク色になる。
  `normalize.mjs:629-630` はセルの format を継承するので、`options:{color:'FF0000'}` のセルに入れたリンク付きの run が FF0000 になる。
  addText にも同じ挙動が前からある（`normalize.mjs:985`）ので、両方まとめて follow-up で直すか記録する。

### m2（Minor）: ooxml-pptx の新しい公開 API に crate 側のテストが無い
- 根拠: `TableMut::set_solid_fill`（`crates/ooxml-pptx/src/write/table.rs:1128`）と `Line::SysDash`（`:298`）は、
  wasm の plan テスト（alpha のみ）と JS の e2e（sysDash）からしか通らない。`crates/ooxml-pptx/tests/tables.rs` に、
  出力の確認と `Err ⇒ byte-identical`（範囲外の幅、不正な ColorSpec）のテストを 1 本ずつ足すとよい。

### m3（Minor）: 安全側の過剰な拒否（記録なし）
- `h: 0` は `INVALID_VALUE` になる（`normalize.mjs:711-713`）。上流は frame を `cy || EMU` で 914400 にして、行高は 0 にする。
- `valign` の大文字 `'C'`/`'M'` と、生のトークン `'t'`/`'b'`/`'ctr'` は拒否される（`normalize.mjs:589`）。上流は `/^c$/i` で置換するか、そのまま書く。
- 1 行の表で `rowH: [0]` と `h` を一緒に指定すると、h を行数で割った高さになる。上流は `Number([0])` が 0 なので 0 にする（nit 相当）。

### 参考
- #903（loop-m1u12）が `deck.rs`、`plan.rs`、`normalize.mjs`、ADR-0037 に触れている。後にマージする方で衝突を解消する必要がある。
- 結合セルの辺は `border_cells` の正規化に従う。たとえば origin の lnB は結合範囲の最終行に書かれる。上流は origin の tcPr に 4 辺すべてを書く。
  note の「canonical merge markup」の範囲として許容した（PowerPoint での表示は確認していない）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 3 / nit 0）
