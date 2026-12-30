# PR #858 レビュー（Opus, round 4）

対象: loop-du2 @ a1e9aed2

## 結論（先に）
round 3 の M1（文書全体の break 合計に上限が無く Node が OOM）は直った。converged: yes。

## 前ラウンドの解消状況
- M1: 直った。run は break を `{kind:'breaks', count}` で持ち、`toPlan` は展開の前に `countBreaks` で合計を数え、541,187 を超えると `INVALID_VALUE` で止まる。
  - probe（`--max-old-space-size=1024`）: 1 段落に 200 run × 100,000 → `DocxJSCompatError INVALID_VALUE`、13 ms、RSS 54 MB。
  - 同じ run を 3 段落 × 2 回使い回す → 拒否（この unit は 1 セクションのみ。2 セクション目は `UNSUPPORTED_OPTION`）。
  - 変異 `total > 1e12` でテストが 1 件落ちる（実装者の報告。テストは 23/23 通過を手元で確認）。
- PageBreak などの使い回しは入力の要素数に比例するだけで増幅しないので、上限は不要。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
