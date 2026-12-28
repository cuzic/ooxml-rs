# PR #768 レビュー（Opus, round 2）

対象: docs/adr-0039-c1-note @ 83d6a80c61db41db84c934bd33a553d275a2d393

## 結論（先に）
round 1 の 5 件（M1 m1 m2 n1 n2）は 83d6a80c ですべて解消した。`data_only` のブックへの数式の書き込みは、note と § 10 の両方で
`UnsupportedFeatureError`・変更なしと書かれ、理由を § 6（黙った誤読をしない）に置いており、§ 3 の `FormulaUnavailable` の扱いと揃った。
C1 のコード（PR #766）がまだこの拒否をしていない点は、後続の実装 PR で直す前提の目標記述なので、この docs PR の指摘にしない。
新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。旧行「native の読み取り」を削り、§ 10 は「Formula written after `load_workbook(data_only=True)` | written; reads back as `"=text"` |
  `UnsupportedFeatureError`, nothing changed | the native read would return no value (§ 6)」。note も保存と同じく拒否と書く。
- m1: 解消。c16（G-W7 までの `activeTab` 追従、G-W7 で消える）と c38（他ブックからの `copy_worksheet`、fail closed）の 2 行を § 10 に追加。
- m2: 解消。「Who decided」で、ライン lead が § 6 の下で既知に分類し owner が見直せる、と記録。Excel の主張は「native の数式検査が受け付けない」に置き換え。
- n1: 解消（「the binding's date conversion」）。
- n2: 解消（「in the session」）。

## Findings
なし（Blocker/Major）。参考までに、note の「§ 10, new known differences」の要約行は、c16・c38 と C1 の行（`"==x"`、日付の型、
整数値の float、`data_only`）を列挙していないが、C1 の行は直前の箇条で触れており、表が正なので指摘にしない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
