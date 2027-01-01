# PR #1009 review round 3（Claude Opus）

対象: test/pptxgenjs-m2-cases @ 39168d9e

## 結論（先に）
round 2 の M1 は直った。`text: []` のセルは、上流と同じくリンクを書かない（`src/gen-xml.ts:1340-1342`）。
e2e テストはこの形を拒否のループから外した。代わりに、`<a:p><a:endParaRPr/></a:p>` だけが書かれ、
`hlinkClick` もスライドの関係も無いことを確かめる。ほかの 3 形（`''`、`'\n'`、空の run にリンク）は、
今までどおり `LinkSlideNotFound` で拒否され、base は変わらない。
ADR の M2 unit 1 の文には、空の配列についての置き換えが note で追記された。
nit1 のコメントも足されている。

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）。マージは CI 全緑が条件。
