# PR #784 レビュー（Opus, round 1）

対象: loop-m1u7 @ ea27414103191859f4f92d62eadeaafadafc4a48

## 結論（先に）
Rust 側（plan の新フィールド、範囲、拒否の path、適用前の検証）とテストは良い。JS の段落グループ化で、
**shape レベルの `bullet` と `tabStops` を配列テキストの全段落に適用している**が、PptxGenJS 4.0.1 は
`bullet` を先頭の項目にしか継承せず、`tabStops` は配列の項目に一切継承しない。`Ok` で upstream と違う
デッキを書くので Major。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: shape レベルの `bullet` / `tabStops` を配列テキストの全段落に継承している（upstream は先頭項目だけ／継承なし）
- 根拠: upstream `src/gen-xml.ts:1206` は `idx === 0` の項目にだけ `opts.bullet` を入れ、
  `src/gen-xml.ts:1279-1284` の pPr 継承は `align`/`lineSpacing`/`lineSpacingMultiple`/`indentLevel`/
  `paraSpace*` だけで `bullet` と `tabStops` を含まない（1291 の後段コピーは pPr 生成の後で、`bullet` も除外）。
  PptxGenJS 4.0.1 の dist を JSZip のスタブで実行して slide1.xml を比べた:
  - `addText([{text:'A',options:{breakLine:true}},{text:'B',options:{breakLine:true}},{text:'C'}], {bullet:{type:'number'}})`
    upstream: A だけ `buAutoNum`、B と C は `buNone marL=0 indent=0`。
    PR（`textObject` の出力）: A・B・C の 3 段落すべてに `autoNum` と `marL 342900`。
  - `addText([{text:'A',options:{breakLine:true}},{text:'B',options:{}}], {bullet:true})`
    upstream: B は `buNone`。PR: B も `buChar •`。
  - `addText([{text:'A',options:{}}], {tabStops:[{position:1}]})` と
    `addText([{text:'A',options:{breakLine:true}},{text:'B'}], {indentLevel:1, tabStops:[{position:2}]})`
    upstream: `tabLst` なし（`lvl="1"` は両段落に付く）。PR: 全段落に `tabStops`。
  - `addText([{text:'A',options:{bullet:false}}], {bullet:true})` upstream: `!itext.options.bullet` なので
    shape の bullet が入り `buChar`。PR: `buNone`。
  - 文字列テキスト（`'A\nB'`、`[{text:'A\nB'}]`）は両者とも全行に bullet で一致する。
  新しいテスト（`paragraph options group, inherit, and conflict atomically`）は
  `[{text:'c'},{text:'d'}]`（1 段落）しか見ておらず、shape の bullet が 2 段落目以降に及ぶ場合を検査していない。
- 修正案: `adoptParagraph` の `defaults` を、`bullet` は「配列の先頭項目（とそこから改行で分かれた行）・
  文字列テキスト」だけ、`tabStops` は文字列テキスト（と項目 0 が shape の options を共有する場合）だけに
  効かせる（`src/gen-xml.ts:1206,1279-1284` を引く）。項目 0 の `bullet:false` は upstream どおり shape の
  bullet に置き換えるか、矛盾として `INVALID_VALUE` で拒否する。上の 4 ケースを model テストに足す。
  upstream に合わせるのでなく拒否で済ませる場合は、その組み合わせ（配列テキスト + shape の `bullet`/`tabStops`
  で 2 段落以上）を `INVALID_VALUE` にし、ADR note の既知の差に書く。

### m1（Minor）: upstream が黙って既定値にする 0 を拒否している
- 根拠: upstream は `paraSpaceBefore`/`paraSpaceAfter`/`lineSpacing` の 0 を出力せず（`src/gen-xml.ts:865,877-882`）、
  `bullet.indent: 0` は 27pt（887 行 `if (bullet.indent)`）、`tabStops[].position: 0` は 1 in（938 行 `|| 1`）、
  `startAt: 0` は 1（894 行）にする。PR はこれらを `INVALID_VALUE` にする（`spacingPoints` の `pts >= 1` など）。
  警告のある値ではないので §5 の拒否対象ではなく、AC2 の shadow `blur: 0` 等（既定値扱い）とも揃わない。安全側の過剰拒否。
- 修正案: 0 は upstream どおり省略／既定値にする（四捨五入で 0 になる非 0 値の拒否は残してよい）。

### m2（Minor）: 番号付き bullet の `buFont +mj-lt` / `buSzPct` は API 不足なのに既知の差として出荷している
- 根拠: タスク仕様は「足りない API は Open questions に書いて止める」。`BulletSpec::AutoNumber`
  （`crates/ooxml-pptx/src/write/formatting/paragraph.rs:221`）に font/size が無いのを ADR note の既知の差に書いて進めた。
  番号のフォントが本文フォントになり、見た目が upstream と変わる。
- 修正案: PR 本文の Open questions に上げ、owner 判断（既知の差として受け入れるか、ADR-0016 に AutoNumber の
  font/size を足す follow-up）を記録する。

### n1（nit）: `tabStops: []` の出力を検査していない
- 根拠: `tests/paragraph.rs` の `paragraph_formatting` は `{"tabStops":[]}` を入れるが、upstream は空の
  `<a:tabLst></a:tabLst>` を書く（`src/gen-xml.ts:937-941`）のに対し、出力を assert していない。

## その他の確認
- Rust: 各範囲（marL/indent/spcPts/spcPct/buSzPct/startAt/tab pos/タブ 32 個）の両側境界と拒否 path、
  `paragraph_tab_limit_precedes_application`（適用前の検証）、`Err` で base 不変を確認。
- main からのテスト削除は model テストの未対応キー一覧から `bullet` を外した 1 箇所だけで、対応したので妥当。
- 干渉: #782 が `ooxml-pptx-wasm/src/{deck,plan}.rs` と `pptxgenjs-option-contracts.mjs` を触る。後にマージする方は衝突解消が要る。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
