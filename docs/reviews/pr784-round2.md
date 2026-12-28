# PR #784 レビュー（Opus, round 2）

対象: loop-m1u7 @ c93359a39079d37cd37f26edabbbdc4b550689ce

## 結論（先に）
M1 は PptxGenJS 4.0.1 の実出力と突き合わせて解消を確認した（配列の bullet は項目 0 だけ、後続は buNone、
shape の tabStops は配列項目に届かない、文字列は全行。1 段落に 2 つ目の pPr が要る組み合わせは拒否）。
main の取り込みは両側の追記を残しただけで欠落なし。テストの弱化は意図した 0 値の受け入れと、
`[{text:'c'},{text:'d'}]` + shape bullet の拒否への置き換えだけ。新しい Blocker/Major なし。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。下のプローブで upstream と一致。
- m1: 解消（0 は省略／既定値。`startAt: 0` → 1、`bullet.indent: 0` → 27pt、`position: 0` → 1 in）。
- m2: 意図的に follow-up（PR 本文に記録のこと）。
- n1: 解消（JS の model テストと `empty_tab_stops_write_an_empty_list`）。

## M1 の検証
pptxgenjs 4.0.1 の dist（JSZip 3.10.2）で slide1.xml を書き、PR の `textObject` の plan と比べた（shape options は各行の右）:

| ケース | upstream | PR |
| --- | --- | --- |
| `[{A\nB},{C,options:{}}]`, `bullet:true` | A・B に buChar、C は buNone | 同じ |
| `[{A,breakLine},{B\nC,options:{}}]`, `bullet:true` | A に buChar、B・C は buNone | 同じ |
| `[{c},{d}]`, `bullet:true` | 1 段落に pPr 2 つ（d が buNone） | `INVALID_VALUE text[1].options.bullet` |
| `[{A}]`, `tabStops` | tabLst なし | tabStops なし |
| `[{A,breakLine},{B}]`, `indentLevel:1, tabStops` | 両段落 `lvl="1"`、tabLst なし | 同じ |
| `[{A,{bullet:{type:'number'},breakLine}},{B}]`, `bullet:true` | A は autoNum、B は buNone | 同じ |

項目 0 の own `tabStops` は shape のものより優先される（`item0tabs`）。拒否経路は既存の atomic テスト
（`assert.deepEqual(await plan(), result)`）の中にあり、plan は変わらない。

`git show --remerge-diff cb4bcde8`: ADR note と model テストの 2 か所とも、衝突マーカーを消して両側を残しただけ。

## Findings

### m3（Minor）: 配列テキストで shape の `bullet: false` が buNone を書かなくなった
- 根拠: `addText([{text:'A',options:{breakLine:true}},{text:'B'}], {bullet:false})` は round 1 の
  コードでは両段落 `{none:true}`、今は両段落 bullet なし（文字列 `'A\nB'` は今も `{none:true}`）。
  upstream は bullet の無い項目すべてに buNone を書く。ADR note の「explicit `false` writes it」と
  配列テキストでずれる。addText は placeholder を持たず、テキストボックスが継承する箇条書きは通常ないので
  見た目への影響は小さい。
- 修正案: `on(paraDefaults.bullet)` が偽で `paraDefaults.bullet` が none のときは、配列項目にも
  `NO_BULLET` を既定として渡す（または note に既知の差として書く）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2（m2 持ち越し、m3） / nit 0）
