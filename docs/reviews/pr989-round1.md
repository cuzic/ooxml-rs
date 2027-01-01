# PR #989 レビュー（Opus, round 1）

対象: impl/pptxgenjs-fill-type @ f7d570c2b931040ff044486f02aff0ab8ee69436

## 結論（先に）
`fill.type` と `tableFill.type` の実装は上流 4.0.1 と一致した。pptxgenjs@4.0.1 を実際に動かし、
addShape・addText・roundRect・runs の addText・表のセル・表全体の fill・autoPage・master の rect で
dump.py を比べ、fill に差は無かった。fill の省略（`<a:noFill/>`）と `'none'`（要素なし）も正しく区別されている。
拒否の規則は §5 と既存の fill の規則に合う。converged: yes（Blocker/Major 0）。Minor 1 件は follow-up でよい。

## 前ラウンドの解消状況
初回のため無し。

## 検証したこと
- 手元: `node --test test/pptxgenjs-model.test.mjs`（186/186）、`harness.test.mjs`（13/13）、
  `scoreboard.mjs --check`（最新。`M1 10/10, cases compared 343/354, refused 489/489`）、
  `test/generate-compat-table.mjs --check`。wasm は PR head から build.sh で作った。
  `case_defect_*` の upstream 側の dump 失敗は既存（名前 `<&>"` の上流の欠陥）。
- 上流との比較プローブ（upstream と ours を別プロセスで書き、dump.py の出力を比較）:
  - shape/text/roundRect × {省略, `{type:'none'}`, `{type:'none', color, transparency:50}`,
    `{type:'solid', color, transparency:30}`, `{type:'solid', color:'accent2'}`, `{type:'solid', color, transparency:0}`}:
    省略は両方 `{type:'none'}`（noFill）、`'none'` は両方 fill 無し、solid は色・alpha とも一致（transparency 0 は両方 alpha 無し）。
  - runs 配列の addText に `{type:'none', color}`: 一致（fill 無し）。
  - 表: 表の fill `{color, transparency}` の下で、セル `{type:'none'}`・`{type:'none', color, transparency}` は fill 無し、
    fill 無しのセルは継承、文字列と solid は自分の色。表の fill `{type:'none', color}` の下で、fill 無しのセルは fill 無し、
    セル自身の色は残る。表の fill `{type:'solid', color}` は継承。すべて一致。
  - autoPage（30 行、奇数行のセルに `{type:'none'}`、表の fill `EEEEEE`）: 分割後の全ページで一致。
  - `defineSlideMaster` の `rect` に `{type:'none', color}`: 両方 spPr に fill 無し、隣の fill 省略の rect は両方 `<a:noFill/>`。
  fill 以外の差（空の txBody、`rtlCol`、線の `dash`、layout 名、notes）は harness が既に正規化しているもので、この PR と無関係。
- 手書きの変異 2 つ（shape の `'none'` を `{none:true}` にする、セルの `'none'` を表の fill で埋める）はどちらも model テストで落ちた。
- CI: PPTX package tests、PptxGenJS harness、Rust はすべて緑（libreoffice は実行中）。

## 論点ごとの判断
- **`'solid'` で color 無しの拒否**: 上流は警告して黒を書く。§5 の「警告だけの値は拒否、黒への fallback はしない」に
  そのまま当たり、color の無い `{ transparency }` を既に拒否しているのとも揃う。妥当。
- **`''`・`null`・`'None'` の拒否**: 上流では falsy の `''`/`null` は solid、`'None'` は fill 無しになるが、
  いずれも d.ts の union（`'none' | 'solid'`）の外。既存の enum 系オプション（`shadow.type` など）も union 外を
  `INVALID_VALUE` にしており整合。安全側。
- **`'none'` の隣の color/transparency を検査して使わない**: 上流は値を見ないので、不正値の拒否は上流より厳しいが安全側で、
  `shadow.type: 'none'` と同じ扱い。`'none'` の隣の正しい値は受理して使わず、出力は上流と一致する。妥当。
- **生成ケースの更新**: `{ color, type: 'solid' }` は UNSUPPORTED から比較値に移り、拒否側に `{type:'solid'}`・
  `{type:'gradient', color}`・`{type:'none', color:'bogus'}` が INVALID として入った。`{glow:1}` の UNSUPPORTED が
  「未知キー」の拒否を引き継いでいる。`sub('fill', 'fill', 'type', …)` の比較値は base の `color: 'FF0000'` と組になり、
  `'none'` で色を無視する経路も比べている。スコアボードの差分（case_fill 12 → 22、demo_shape 2 の拒否理由が
  `points` に移った）も説明と合う。正しい。

## Findings

### m1（Minor）: 公開型 `pptxgenjs.d.ts` が `type` を受けない
- 根拠: `packages/pptx/src/pptxgenjs.d.ts:33`（`ShapeOptions.fill`）と `:156`（`TableFormat.fill`）が
  `string | { color: string; transparency?: number }` のまま。契約は `type` を受けるのに、TypeScript の利用者が
  `fill: { type: 'none' }` と書くと、余分なプロパティと `color` の欠落で型エラーになる。契約・互換表・ADR の note と型が食い違う。
- 修正案: 両方を `string | { color: string; transparency?: number; type?: 'solid' } | { type: 'none'; color?: string; transparency?: number }`
  にし、`test/ci-node.sh` の `imports.mts` に 1 行足して tsc で確かめる。

## PR #988 との衝突（後からマージする側がすること）
`git merge-tree` で #988 の head と試した結果、テキストの衝突は `docs/adr/0037-pptxgenjs-compatible-api.md` の末尾だけ
（両方が最後に節を足す）。`normalize.mjs`・契約・互換表・model テスト・スコアボードは自動で混ざる。後からマージする側は:
1. ADR-0037 末尾は両方の節を残す（順序はマージ順）。後の節の「Result」のスコアを、両方入った状態の値に直す。
2. `docs/compat/pptxgenjs-scoreboard.md` は自動マージを信用せず、`node packages/pptx/test/pptxgenjs/scoreboard.mjs`
   で作り直して `--check` を通す（#988 は harness/scoreboard.mjs と known-differences を変え、M2 デモを比較に入れるので、
   行もスコアも変わる）。
3. `packages/pptx/test/pptxgenjs-compat-table.md` は `node packages/pptx/test/generate-compat-table.mjs` で作り直して `--check`。
4. 意味の衝突の確認: #988 の placeholder 複製（`frame(api, 'rect', {}, …)`）は fill 省略なので `{ none: true }` のまま影響無し。
   #988 の `background.fill`（deprecated 名）は `slide.background` 側で、この PR の `fill` 契約とは別経路。
   M2 デモの表（`tableFill.color`/`transparency`）は `fillColor` を通るので、マージ後に harness で demo_table の結果が変わらないことを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
