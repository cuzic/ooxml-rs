# PR #568 レビュー（Opus, round 1）

対象: impl/pptx-template-t4 @ f6882b82b6a21826db0f7a2c5c88ba22ecfb3271

## 結論（先に）
Wasm 境界は薄く、Rust の `Error` は `InvalidData` → `TemplateError.errors`（全件）、それ以外 → `TemplateError.code = kind()` に正しく写る。
`validateData` の打ち切りは Issue #560 の決定どおり（`limit + 1` 件まで、`limit: 0` も含む）、`renderPptx` の入力は変わらず、
バンドルは import なし・`fetch` なしで動き 1,612,305 バイト。docxtemplater 差分テストは実在し、両者の出力を段落テキストとレベルで実際に比べている。
手元のプローブで JS から届く panic は見つからなかった。Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（プローブ、手元で wasm をビルドして Node 26 で実行）
- 壊れた JSON、10 万段の `[`、5000 段の入れ子配列のデータ、5000 段の入れ子の info、空・文字列・`null` の pptx、ほかのテンプレートへの描画、
  20 万スライド分のエラー、300 スライドの描画: すべて `TemplateError` か `DataError[]` で返り、trap しない。その後の呼び出しも正常。
- `reference/fixtures/pptx` の全 33 ファイルを解析し、型どおりのダミーデータで描画した: 25 件が成功、8 件が `InvalidData`（テンプレートの問題）。panic は 0 件。
- `TemplateMismatch` は JS から到達しない: `render` は渡された bytes をその場で解析し直すため（ADR §7 の `renderPptx(pptx, data)` に info が無いのと整合）。
  ほかのテンプレートの info を使った誤りは `validateData` 側で `UnknownLayout` 等になる。
- d.ts と実際の形: `info_json` の `layouts`/`fields`（`properties` は objectList のときだけ）/`slideLayout {name|null, type|null}`/`problems`（`shape`・`paragraph` は省略可）と一致。
- CI の `pptx-node` は `xlsx-node` と同じ形（Rust 1.99、wasm-bindgen 0.2.130 の固定、`npm ci` でロックファイル、python-pptx は固定 requirements）。CI ログで 6 テストすべての実行を確認した。

## Findings

### m1（Minor）: `renderPptx` は文字列の `data` を JSON として読まず、`validateData` と非対称
- 根拠: `validateData(info, json)` は `[]` を返すが、同じ文字列を `renderPptx(pptx, json)` に渡すと `TemplateError` の `WrongType`（path `""`, "Expected an object."）。
  モデルの返答文字列をそのまま両方に渡すページで分かりにくい。ADR §7 の `renderPptx(…, data: unknown)` には反していない。
- 修正案: `renderPptx` も文字列を JSON として扱うか、d.ts の JSDoc に「文字列はそのまま JSON 文字列値として扱う（先に `JSON.parse` する）」と書く。

### m2（Minor）: 孤立サロゲートを含む文字列 `data` が `validateData` を黙って通る
- 根拠: 生の U+D800 を含む JSON 文字列を `validateData` に渡すと `[]`（wasm-bindgen の UTF-8 変換で U+FFFD に置き換わる）。
  同じ値をオブジェクトで渡すと `JSON.stringify` が `\ud800` にエスケープし、serde_json が `InvalidJson`（path `""`, "unexpected end of hex escape"）。
  つまり検証が通ったデータを `JSON.parse` して `renderPptx` に渡すと失敗しうる。モデル出力では稀。
- 修正案: JS 側で `String.prototype.isWellFormed()` を確かめ、偽なら `InvalidChar`（または `InvalidJson`）を返す。テストを 1 件足す。

### m3（Minor）: 初期化の失敗がキャッシュされ、再試行できない
- 根拠: `src/api.js` の `ready ??= initialize()` は reject した Promise も保持する。ブラウザ版で `.wasm` の取得が一時的に失敗すると、そのページでは以後すべての呼び出しが失敗する。
- 修正案: `ready = initialize().catch((e) => { ready = undefined; throw e; })`。

### m4（Minor）: merge-pr スキルのチェック数が更新されていない
- 根拠: `.claude/skills/merge-pr/SKILL.md` は「ジョブを増減したら同じ PR でここも直す」と書き、`n -ge 9` のまま。この PR で 10 件になる。
  Issue #560 の触ってよいファイルに含まれていないので、マージ時に Claude が直す（`n -ge 10` と説明文の「ci.yml の 9 件」）。

### m5（Minor）: 英語プロンプトがキー名 `layout` を明示しない
- 根拠: en は "Each entry in "slides" must specify its layout"、ja は「layout と」と書く。en ではモデルが `layoutName` などを返す余地があり、
  検証ループで直るとはいえ 1 往復を無駄にしうる。説明文はテンプレートの文字列をそのまま埋め込み、改行や `"` を含むと行構造が崩れる（作者が制御する入力なので Minor）。
- 修正案: en を `must have a "layout" key naming one of the layouts below` に。説明文は `JSON.stringify` で引用するか改行を空白に置き換える。

### n1（nit）: `package.json` の `exports` にバンドルが無い
- `@ooxml-rs/pptx/dist/template.bundle.js` は `exports` により import できない（ファイルとしては同梱される）。コピーして使う想定なら問題ないが、
  `"./bundle": { "types": "./dist/template.bundle.d.ts", "default": "./dist/template.bundle.js" }` を足すと発見しやすい。

### n2（nit）: d.ts の型検査が CI に無い
- xlsx には `tsc --noEmit` のジョブがあるが、pptx の d.ts は一度もコンパイルされない。現状の d.ts は読んだ限り正しい。

### n3（nit）: `validateData(info, data, null)` は分割代入で `TypeError`。`TemplateError.code` は ADR §7 に無い追加（PR 本文には記録あり）なので、T4 note にも一言あるとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 5 / nit 3）
