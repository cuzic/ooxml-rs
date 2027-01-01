# m2u3（autoPage）がループで failed になった原因

対象: herdr-cocla loop のタスク `m2u3`（ADR-0037 M2、`addTable({ autoPage })`）。ブランチ `loop-m2u3` @ 475fd894。
調べたもの: `.loop/state.json` の m2u3 の履歴（2026-12-31 03:16Z〜13:11Z の 17 件）と、review ジョブの結果（herdr-cocla の結果 JSON の
`findings`）。worker のログは読んでいない。

## 結論（先に）

ループ側と製品側の両方が原因で、**failed を決めたのは製品側**。

- **ループ側**で、実装とレビューの試行の多くが空振りした（17 件中 9 件）。ただし、これで failed になったのではなく、時間を使っただけ。
- **製品側**では、実装が通った後の review が 4 回続けて P1 を出した。直すたびに、別の入力で同じ種類の不具合が見つかった。
  そのまま targets（muse → codex → sonnet）を使い切って `every target failed` になった。
  レビューが挙げた不具合は本物で、仕様（ADR-0037 M2）の判断が要るものではない。

## ループ側（9 件）

| 時刻（Z） | 種類 | 中身 |
|---|---|---|
| 03:16, 11:59 | implement muse `trust_prompt`（undelivered） | Muse の hook 承認待ちで依頼が配達されず、codex に回った（計画 D3） |
| 04:07 | implement codex `verify` | 1 回目の実装が verify で落ち、04:17 の差し戻しで通った（ループの正常な動き） |
| 04:27, 05:09 | review codex `review_timeout` | レビューの結果が protocol_incomplete で返らなかった |
| 05:14, 05:24, 05:34 | review codex `review_busy` | レビューの worker が not_ready のまま。その後 11:59 まで止まっていた |

## 製品側（review の指摘）

| 回 | 指摘 | 内容 |
|---|---|---|
| 1 | P1 | `autoPageRepeatHeader` と `rowH` を指定すると、ヘッダーを繰り返したページの `rowH` の長さが行数と合わず、`INVALID_VALUE` で拒否される。上流は元の配列を渡し、不足分を `Number(rowH)` で補う（`src/gen-objects.ts:981-982`、`src/gen-xml.ts:259-268`） |
| 2 | P1 | 数値の run（`text: 42`）が分割後に消え、その `hyperlink: { slide: 99 }` も一緒に消える。そのため Rust の `LinkSlideNotFound` の検査を通り抜ける |
| 3 | P1 / P2 | 数値の run がセルから継承したリンクを見落とす。補った空 run が、上書き済みのセルのリンクを復活させる |
| 4 | P1 / P2 | 続きのページに補った空 run が、どの元の run も使っていないセルのリンク（slide 99）を持ち、`LinkSlideNotFound` で write が失敗する。CRLF を LF で分けると CR が残り、段落が 1 つ増える |

いずれも `packages/pptx/src/pptxgenjs/auto-page.mjs` の不具合。どれも、分割のために run とリンクの継承を組み立て直す処理が、
通常の `addTable` の正規化（`normalize.mjs`、実効リンクの規則は 680 行目）と食い違うところで起きている。
回ごとに 1 つの入力だけを直したので、同じ種類の食い違いが次の回に別の入力で見つかった。

## 次の手

- m2u3 はループの外の普通の PR で作り直す（計画 W11、D2）。直し方の方針: 分割は上流の行数計算（`src/gen-tables.ts`）にだけ使う。
  run・リンク・改行は通常の `addTable` と同じ正規化を 1 回通し、その後の値を各ページに配る。これで「ページ分割しないとき」と
  「1 ページに収まる autoPage」の plan が同じになるので、その等価性をテストで固定する。
- 上の 6 件の入力は、そのまま回帰テストにする。
- ループ側の件は、計画 D3（Muse の hook 承認）と herdr-cocla の review の待ち方の問題。このリポジトリでは直さない。
