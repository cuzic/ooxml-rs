# PR #962 レビュー（Opus, round 2）

対象: impl/pptxgenjs-harness-diffs @ c0737753464ad3c91001c40ac193afbfb5d1273f

## 結論（先に）
- round 1 の M1・M2・m1 は解消した。`endParaRPr` は、pptxgenjs@4.0.1 を実際に動かして比べたすべてのケースで上流と一致した。
- ただし M2 の修正が、`defineSlideMaster` で定義したレイアウトのプレースホルダーまで「継承」側に入れている。
  - これは上流が自分で書く shape なので、上流は `buNone`/`marL=0`/`indent=0` を書く。ours は書かなくなった（新しい Major 1 件）。
  - 修正は 1 行で済む。
- converged: no（Major 1）。

## 前ラウンドの解消状況
- M1: 解消。known から外れ、ours が上流の条件どおりに `endParaRPr` を書く。pptxgenjs@4.0.1 と ours を同じオプションで動かし、dump.py と `compare()` で比べた。次のケースはすべて差 0:
  - 書式なし
  - shape の fontSize
  - 後の run だけが fontSize を持つ（上流は、それ以降の段落に sz を持ち越す）
  - 空の段落を挟む
  - 空文字列だけ（`sz=3000`）
  - `\n\n` の空行
  - fontFace だけ（上流は sz を書かない）
  - bullet の混在
  - 表:
    - 既定（12 pt、空のセルを含む）
    - セルの fontSize と fontFace（ea/cs にも入る）、`\n` で複数の段落
    - run だけの fontSize
  - スライド番号（`lang="en-US"` だけ）
  - 手で 48 pt と 12 pt に書き換えると `endPara.sz` の差として出る（harness テスト）。
- M2: 解消。`load` したテンプレートの本文プレースホルダー（slideLayout2 の idx 1）の出力を確かめた。
  - bullet 未指定の段落は `pPr` を持たず、継承する。
  - `bullet:false` の段落だけが `buNone`/`marL=0`/`indent=0` になる。
- m1: 解消。`name !== 'lvl1pPr'` を外す変異は、新しい lvl2 のテストで落ちる（1 fail）。`every`→`some` の変異は、規則ごと消えたので対象外。
- nit: ADR-0037 の M1 unit 7 の note が新しい note と食い違わなくなった。範囲外の 2 件は follow-up に回った。
- 手元で回したもの:
  - build.sh、`cargo test -p ooxml-pptx-wasm --test harness_diffs`（6 pass）
  - pptxgenjs-model.test.mjs（162 pass）、harness.test.mjs（4 pass）
  - `scoreboard.mjs --check`（M1 3/4、all 3/81）

## Findings

### M1（Major）: `defineSlideMaster` のプレースホルダーに入れた段落が `buNone`/`marL=0`/`indent=0` を失った（round 1 の M2 修正による退行）
- 根拠:
  - `normalize.mjs` の `textObject` は `finishBullet(p, !target)` を呼ぶ。プレースホルダーを対象にした段落では、読み込んだレイアウトか定義したレイアウトかを区別せずに既定値を外す。
  - `defineSlideMaster` のレイアウトとプレースホルダーは、上流が自分で書く shape。上流は次を書く（probe: master `M` に body プレースホルダー、`addText('Body text', { placeholder: 'body', fontSize: 14 })`）:
    - スライドの段落: `<a:pPr indent="0" marL="0"><a:buNone/></a:pPr>`（`src/gen-xml.ts:930-935`）
    - レイアウトの `lstStyle`: `lvl1pPr indent="0" marL="0"` と `buNone`（`src/gen-xml.ts:1174`）
  - ours の出力:
    - スライドの段落は `pPr` を持たない。
    - 定義したレイアウトのプレースホルダーは `<a:lstStyle/>`。
    - したがってマスターの bodyStyle を継承する。
  - dump の差は `paragraphs.*.marL`/`indent`/`bullet`。round 1 の head ではこの 3 つは一致していた。
  - blank テンプレートのマスターは lvl1 が `buNone` で marL も無いので、blank デッキでは見た目は同じになる。
  - 見た目が変わる場合: ADR-0036 により、`load` したデッキの bodyStyle に bullet や字下げがあると、`defineSlideMaster` のレイアウトでも bullet が出る。
  - commit メッセージの「buNone/marL/indent 0 only for shapes upstream writes」という意図とも合わない。
  - テストが無い（model テストは読み込んだレイアウトのプレースホルダーだけを見ている）。
- 修正案:
  - `finishBullet(p, !target || layout.defined)` にする。
    - 手元で当てると model テストは 162 pass のまま。
  - 定義したレイアウトのプレースホルダーのケースを model テストに足す。
  - ADR-0037 の note の「except in a placeholder」を「読み込んだレイアウトのプレースホルダー」に絞る。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
