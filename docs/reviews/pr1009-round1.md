# PR #1009 レビュー（Opus, round 1）

対象: test/pptxgenjs-m2-cases @ 8a868b207231811ff1715fc1b58ba051100ac2d9

## 結論（先に）
M2 の生成ケースは契約（`optionsOf('M2')`）から導かれていて、M2 の全キーと 3 つの呼び出し形にケースがある。直した 2 件は
pptxgenjs@4.0.1 の出力と一致し、既存のデモと M1 の結果は変わっていない。ただし golden の仕組みに抜け道が 1 つある。
ours が write を拒否しても、golden のあるスライドは合格になる（M1）。PR の note に書いた「write の拒否は全スライドを
fail にする」という規則と食い違い、テストも無い。converged: no。

## 前ラウンドの解消状況
round 1 なので無し。

## 確認したこと（問題なし）
- 手元: `node --test test/pptxgenjs/harness.test.mjs` 19 pass、`node --test test/pptxgenjs-model.test.mjs` 194 pass、
  `scoreboard.mjs --check` 緑（M1 10/10、all 48/81、M1 ケース 345/356・489/489、M2 38/40、M2 ケース 389/406・191/191、18.5 s）。
  wasm は PR head と同じ crates から作られたものを使った（Rust の変更は無い）。
- golden の照合（`goldenRefusal`）: code・path・件数・順序の完全一致で、一部一致、順序違い、別 API、拒否なし、
  `phase: 'exception'` はどれも fail。golden はスライド単位（`<module>/<id>`）なので、別スライドの拒否では合格しない
  （テスト「the scoreboard passes a refused slide only through its golden」の slide 2）。モジュールの setup・demo・exception の
  拒否は golden より先に判定され、fail のまま。形式の壊れた golden は読み込みで止まり、存在しないスライドの golden は実行を失敗させる。
- 直した 2 件: `case_m2_combinations` を両ライブラリで書いて `slide1.xml` を比べた。セル自身の `fontSize: 0`（sz なし、
  後の run と endParaRPr にサイズが残る）と `text: []`（`<a:p><a:endParaRPr/></a:p>`）は上流と同じ。上流の
  `dist/pptxgen.cjs.js:5308`（`!cellOpts[name] && cellOpts[name] !== 0`）と `:6262-6294` で確認した。段落をまたいでサイズが残ること、
  `fontFace` のある 0 のセルについても手書きのプローブで一致した。
- スコアボードの差分で、per-slide と per-case の既存の行は 1 行も消えていない。デモと M1 のケースの結果は変わらない
  （焦点 4・5）。`run-demo.mjs` の pending レコードは、各ケースがスライドをちょうど 1 枚足すこと（既存の検査）を前提に
  ケースのスライドへ移る。isolated なケースの setup は従来どおりモジュールに記録される。
- CI の `pptx-pptxgenjs`: 「Run the demos … scoreboard」のステップは 113 s。main（b7192952）では 99 s で、差は +14 s（ジョブ全体は 2 分 15 秒）。
- 残した差のうち、autoPage で上流が訪れないセル（`case_m2_slide.addTable` 62.1・62.2）は、訪問順を再現しないと直せない。
  fail のままにする判断は妥当。

## Findings

### M1（Major）: ours が write を拒否しても、golden のあるスライドは合格になる
- 根拠: `scoreboard.mjs` の `scoreModule` は golden の分岐（`goldens.get(…)` → `return … pass: true`）を
  `if (ours.write) return fail('write refused: …')` より前に置いている。isolated なケースのスライドごとの `write` も見ていない。
  プローブ（テストと同じ形の records で `ours.write = { code: 'INVALID_VALUE', api: 'pres.write' }`、golden はスライドの拒否と一致）:
  `scoreModule(...)` → `[true, undefined]`。スライドごとの `write` でも合格になる。
  PR が足した ADR note の「A module-level refusal (setup, presentation call, write) still fails every slide」に反する。
  基準 5 にも反する（write の拒否は golden が期待していない拒否）。ハーネスのテストは setup の拒否しか確かめていない。
- 修正案: golden の分岐の前で `ours.write`（と `oursById.get(origin)?.write`）を fail にし、write の拒否で golden が
  合格しないテストを足す。

### m1（Minor）: golden の合格は `leftover` を見ない
- 根拠: `expectedRefusal` は、拒否した呼び出しがスライドに何かを残していたら fail にする（PR #975 m5）。golden の分岐は
  `leftover` を見ない。プローブで `leftover: ['table']` を付けても合格した。いま `leftover` を記録するのは isolated なケースだけだが、
  golden の仕組みはケースのデッキにも効くと note に書いてある。
- 修正案: golden の分岐でも `leftover` が空であることを条件にする（または、効かない理由を note に書く）。

### m2（Minor）: ADR 本文と note の golden の規則がずれている
- 根拠: § Conformance "Matching" には「Presentation-level refusals … fail every slide of the module, unless the golden expects them」
  とある。実装と note は、モジュールの拒否を golden があっても fail にする。厳しい側なので挙動は安全だが、note は
  § Matching を置き換えるとは書いていない。また § "Upstream-defect slides" の golden dump は同じパス
  `golden/<module>/<id>.json` に置くことになっているのに、`loadGoldens` は `{refusals, reason}` 以外の形を throw する。
  golden dump を 1 つコミットすると scoreboard が止まる。
- 修正案: note に「§ Matching の "unless the golden expects them" をこの規則で置き換える」と書く。golden dump と拒否の golden を
  どう共存させるか（キーで見分ける、ディレクトリを分ける）も決めて書く。

### m3（Minor）: 空の run 配列の修正が、セルや表の `hyperlink` があると効かない
- 根拠: `[{ text: [], options: { hyperlink: { url } } }]`（表は `fontSize: 18`）のプローブ。上流は `<a:p><a:endParaRPr/></a:p>` を書き、
  リンクの関係も作らない。ours は、テキストが空でサイズ付き（sz=1800）、`hlinkClick` 付きの run を書き、スライドに hyperlink の関係を足す。
  条件 `!paragraphs[0].runs.length` が、`run.link` で残した空の run で外れるため。表の `hyperlink` を既定にする ours の拡張でも同じになる。
- 修正案: `text: []` のときは、リンク付きの空の run も作らない（完成デッキの検証に要る場合は、理由を note に書いて known difference にする）。

### m4（Minor）: 表全体の `italic`・`hyperlink` を owner 判断 2 に回す理由を、既存の note と結び付けていない
- 根拠: M2 unit 1 の note（ADR:1646-1647、「Table-level italic and hyperlink also serve as defaults in this facade」）は、
  この拡張を既知の差として決めている。それでも `known-differences.json` には無く、5 ケースが fail する。さらに、既知の差の規則
  （setup unit の表の「Why the drawing is the same」）では、描画の変わるこの差を既知の差として登録できない。
  したがって、この拡張があるかぎり、基準 5 の「M2 のケースが全部通る」は満たせない。上流が無視するキーなので owner 判断 2 に
  当たるという作者の仕分けは妥当。`underline: true` は ours にしか無い描画で、ADR もまだ決めていないので、同じく判断 2 に当たる。
  ただし note は「判断 2 を待つ」としか書いておらず、M2 unit 1 の決定をもう一度開き直すことになる点と、基準 5 を満たせない点が読み取れない。
- 修正案: note の「Left failing」に、「M2 unit 1 の拡張は基準 5 と両立しない。owner 判断 2 で、拡張をやめて上流に合わせるか、
  基準の例外にするかを選ぶ」と書く。挙動は変えない。

### m5（Minor）: 境界のケースが足りないオプションがある
- 根拠:
  - `colspan` に、グリッドからはみ出す値が無い。`rowspan` には 4（3 行に対して）があるが、colspan の maker は残りのセル数を
    `Math.max(3 - v, 0)` で合わせるので、はみ出しを作れない。
  - `autoPageHeaderRows` に、行数以上の値（上の境界）が無い。
  - setup unit の「スロットが既に設定しているキーを addText で渡すと `UNSUPPORTED_OPTION`」（`bullet`・`objectName`・`line`・
    `lineSpacing` とスロットのスタイルキー）に、生成ケースが無い。placeholder の maker は、衝突するキーを渡さない。
- 修正案: 上の 3 つを値の組か `case_m2_combinations` に足す。

### nit1: `expect` 付きのケースのスライドに置いた golden は、黙って無視される
- `scoreModule` は expect の分岐を先に返し、`unusedGoldens` にも載らない。unused として報告するとよい。

### nit2: #1007 と ADR-0037 で衝突する
- `git merge-tree` で、`docs/adr/0037-pptxgenjs-compatible-api.md` の末尾の note が衝突する。後からマージする方は、先に main を取り込む必要がある。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 2）
