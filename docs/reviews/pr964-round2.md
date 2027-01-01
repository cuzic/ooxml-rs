# PR #964 レビュー（Opus, round 2）

対象: impl/pptxgenjs-m1-runs @ f355f0ea5054c4eda93fa26c2f39bc4bc7ff0dd0

## 結論（先に）
round 1 の 4 件は、上流（pptxgenjs 4.0.1）と並べて動かした比較で、どれも直っていた。main（#962）を取り込んだマージの手での衝突解消は、
両側の変更を 1 回ずつ残していて、落としたものも二重になったものも無い。demo_text 02・03 の pass は本物で、XML 全体を比べて残る差は
ADR に書かれた既知の差と、見た目に効かない差だけだった。新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1（文字列 `"0"` の `line.width`）: 解消。`addShape` と `addText` のどちらでも、上流と同じく `w="0"` になる。`"0.0"` も `w="0"`。
  数値の `0` は、addShape では上流と同じ `w="12700"` になり、addText では線の拒否のまま（unit 8）。
- m1（dump.py の `u`/`strike`）: 解消。属性として読むようになった。形から継承した `dblStrike` が、上流と ours の両方の dump に出ることを確かめた。
- m2（`breakBefore: false`）: 解消。`True` 型にしたので、スキーマは `const: true` になり、Rust は parse の段階で `InvalidPlan` を返す。
  `tests/runs.rs` の byte-identical テストと、JS 側でスキーマが拒否することのテストがある。
- n1（小さい `charSpacing`）: 解消。`0.004`・`-0.004`・形の `0.001` の継承は上流と同じ `spc="0" kern="0"` になり、run の `0` は形の値を継承する。

## 確かめたこと
- 上流との比較: round 1 の 22 ケースを、1 ケースずつ別のデッキで作り直して比べた（1 つのデッキにまとめると、上流はスライドをまたいで
  `fontSize` などを漏らすので、別のデッキにした）。`p:spTree` の XML を、lang/dirty/id を除いて正規化して比べた。
  run・改行・番号の開始値・`highlight`・`uFill`・線幅は一致した。残った差は、既存の既知の差か、この PR の範囲外のものだけだった
  （`rtlCol="0"`、上流が run ごとに書く重複した `a:pPr`、リンクの `hlinkClick` の空の属性、番号付き箇条書きの
  `buSzPct`/`buFont`、addShape の `prstDash solid`）。
- マージ f355f0ea の `git show --remerge-diff`:
  - `deck.rs`: この PR の strike/baseline/spacing/kerning と、#962 の `east_asian`/`complex_script` を 1 回ずつ残している。
    `end_para` の書き込みは run のループの後にあり、`continue`（break だけの run）に巻き込まれない。
  - `normalize.mjs` の `outline()`: #962 の、線が無いときや線が空のときの `{}` と、この PR の `unset` の判定を組み合わせている。
    textObject でも、`breakBefore` と `paragraph.endPara = endPara(defaults.sz)` の両方を残している。
  - ADR-0037: #962 の note「ハーネスの差の仕分け」の後に「M1 additional unit A」が 1 回ずつある。
  - 生成物（scoreboard、`plan.schema.json`）は作り直されていて、CI の check も通っている。
- demo_text 02・03: `scoreboard.mjs --check --keep` のデッキの XML を、正規化して全部比べた。run（strike、highlight、u、uFill、
  フォント 3 種、色、サイズ）、`a:br`、`endParaRPr`、`buNone` と `marL`/`indent`、罫線は一致した。残る差は次の 4 つ:
  `rtlCol="0"`（既定値と同じ）、上流の重複した `a:pPr`（PowerPoint は最初の 1 つしか使わない）、罫線の `a:round`
  （#962 の ADR note で書かないと決めたもの）、番号付き箇条書きの `buSzPct 100000`/`buFont +mj-lt`（ADR-0037 unit 7 の既知の差）。
- CI: Rust の test/clippy/codegen、PPTX package tests、PptxGenJS harness/scoreboard は緑（M1 5/6）。libreoffice はレビュー時点で実行中。

## Findings

### m1（Minor）: 2 つの既知の差が、known-differences.json ではなく「dump.py が読まないこと」で除かれている
- 根拠: 番号付き箇条書きの `buSzPct`/`buFont +mj-lt`（ADR-0037 1042 行）と、罫線の `a:round`（「ハーネスの差の仕分け」の note）は、
  ADR では既知の差としている。しかし `known-differences.json` に規則が無く、`dump.py` がこれらを読まないので差として出ない。
  demo_text 03 の pass はこの 2 つを前提にしている。どちらもこの PR が入れた差ではなく、ADR の決定とも合っている。
  ただ、ハーネスでは、これらに後から入った回帰も見えない（例: `buFont` を別の書体で書いても pass する）。
- 修正案: follow-up でよい。dump.py に `buFont`/`buSzPct` と線の join を足し、`known-differences.json` に規則を書いて、除く項目を明示する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
