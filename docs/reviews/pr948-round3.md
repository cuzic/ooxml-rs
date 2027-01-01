# PR #948 レビュー（Opus, round 3）

対象: impl/pptxgenjs-autopage @ 1cfbade8b53a20457dd9e4e67adbd9b41ad94e04

## 結論（先に）

round 2 の M1（途中の空ページ）と m1（補いのセルのリンク）は、挙動として直っている。
pptxgenjs@4.0.1 を実際に動かして比べると、次の 3 つが一致した。

- ページ割り
- ページごとの既定の黒
- 例外になる入力

新しい Blocker と Major は無い。nit が 1 件ある。**converged: yes**。

## 前ラウンドの解消状況

| 指摘 | 状態 |
|---|---|
| M1（途中のページが空になる） | 解消。`check(part, …)` で、どのページが空でも `INVALID_VALUE`（`autoPage`）で拒否する。新しい model テストは、途中の空ページで、何も記録されず（`calls.length === 0`、plan が変わらない）、base も変わらないことを確かめている。実物の上流と比べて、上流だけが例外になる入力は 0 件になった（round 2 では 3,000 件あたり 44 件） |
| m1（補いのセルのリンク） | 解消。断片の元のセルに `options.hyperlink` があれば、そのページをリンク付きと数える。繰り返したヘッダーも、元の行を `origin` から引く。実物の上流と比べて、色の食い違いは 0 件になった（round 2 では約 1.5%） |

## 調べたこと（プローブ。コミットしていない）

- **実物の上流との比較**（pptxgenjs@4.0.1 は packages/pptx の devDependency）: 入力は round 2 と同じ生成器で作り、span ありと span なしで、それぞれ 4 seed × 3,000 件を流した。
  - ページごとのセルの文字: 食い違いは 0 件。
  - ページごとの既定の色（上流の表の `options.color` と、ours の run の `color`）: 食い違いは 0 件。
  - 上流だけが例外になる入力: 0 件。
  - ours だけが例外になる入力: rowspan がページをまたぐ入力だけ（span ありで約 12%）。これは fail closed で、note の「pages whose spans do not close」にあたる。
  - 両方が例外になる入力: すべて `Array expected!` と `INVALID_VALUE autoPage` の組か、`srcCell` の TypeError と `INVALID_VALUE rows[N]`（または colspan）の組だった。
- 手元: `node --test packages/pptx/test/pptxgenjs-*.test.mjs` は 194 pass。
  CI では `PPTX package tests`、`PPTX PptxGenJS harness and scoreboard`、Rust のジョブ（test、clippy、`codegen --check`）が pass。libreoffice は、レビュー時点でまだ走っていた。
- 1cfbade8 の note の変更は、コードの挙動と合っている。
  - 既定の黒: run のリンクか、元のセルの `options.hyperlink` があれば、リンク付きと数える。
  - 空のページ: どのページでも拒否する。oversized word（幅に入らない最初の単語。`src/gen-tables.ts:146-151`）の説明も合っている。

## Findings

### nit1: 数値 run のリンクが、そのページの既定の黒を消す

- 根拠: 上流は、autoPage で数値 run を落とす（`src/gen-tables.ts:80`）。そのため、ページの JSON にその run の `hyperlink` が残らず、そのページには黒が付く。
  この PR は数値 run をリンクごと残すので（既知の差の 1 つ目）、そのページはリンク付きと数えられ、黒が付かない。
  プローブ: 最初の行がリンク付きのセル、最後の行が `[{ text: 'D' }, { text: 42, options: { hyperlink } }]` で、2 ページになる表。
  2 ページ目の色は、上流が `000000`、この PR は無し。
  既知の差から導かれる結果なので挙動は妥当だが、note には書かれていない。
- 修正案: 既知の差の 1 つ目の箇条に「their links also count for the page's default black」を足す。follow-up でよい。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
