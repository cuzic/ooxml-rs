# PR #858 レビュー（Opus, round 3）

対象: loop-du2 @ 7d29b332e78788eee360dd4b8f194e19a21d108b

## 結論（先に）
m1 と n1 は挙動で直った。M1 は 1 つの `TextRun` については直った（上限 100,000 の前後、`1e9`、`"1e9"`、`Infinity` はすべて catch できる `INVALID_VALUE`）。
ただし上限が run ごとなので、上限ちょうどの run を並べれば合計に上限が無く、200 個の run で round 2 と同じ catch できない
heap out of memory が起きる。plan の 16 MiB 上限は Rust 側にしか無く、JS がそこまで届かない。converged: no。

## 前ラウンドの解消状況
- M1 一部解消: 1 run では `100000`/`"100000"`/`99999.5`（→100,000 回）は Ok、`100001`/`"100001"`/`100000.5`/`1e9`/`"1e9"`/`Infinity`/`"Infinity"`/`1e308` は
  `INVALID_VALUE at TextRun.break`。`NaN`/`-1`/`-1e9`/`""`/`false`/`null` は 0 回、`1.5`→2、`" 3 "`→3（上流の `i < options.break` と同じ）。
  複数 run の合計は止まらない（下の M1）。
- m1 解消: `creator`/`lastModifiedBy`/`title`/`subject`/`keywords`/`description` がすべて `""` → `props` は `{}`。上流 `properties.ts:182-203` の `if (options.x)` と一致。
  `null`/未指定は `Un-named`、`" "` は書く（truthy）、`0` は `INVALID_VALUE` のまま。
- n1 解消: 7 つの enum はすべて `Object.isFrozen`、`AlignmentType.FOO = 'weird'` は効かず `alignment: 'weird'` は `UNSUPPORTED_OPTION`。

## Findings

### M1（Major）: `break` の上限が run ごとで、run を並べると合計が無制限になり Node が heap out of memory で落ちる
- 根拠（`node --max-old-space-size=1024`、各 run `{text:'a', break: 100000}` を別々に new して 1 段落に入れ、`toPlan` まで）:
  1 run 0.37 s / 93 MB、10 run 3.1 s / 358 MB、50 run 17.4 s / 1.24 GB（plan はこの時点で約 155 MB、16 MiB の 9 倍超だが `toPlan` は Ok）、
  **200 run → `signal 6`（heap out of memory、catch できない）**。入力は 200 要素の配列だけ。
  同じ `TextRun` を `Array(200).fill(r)` で使い回す場合は参照共有で 5.4 s / 655 MB で Ok になるが、段落の `inlines` は 2,000 万要素になる。
  合計 541,187 個を超える break は必ず `PlanTooLarge` なので（ADR note の計算どおり）、6 run を超えた時点で結果は拒否と決まっている。
- 修正案: 段落と文書の単位で break（または inline）の合計を数え、541,187 を超えたら JS で拒否する。展開前に数えるため、`TextRun` の記録は
  `{kind:'break', count:n}` のように回数で持ち、合計を確かめたあとで `toPlan`（または `paragraph()`）で展開する。
  テストは「上限ちょうどの run を 6 個以上並べると catch できる拒否」と「同じ run の使い回し」を足す。note に合計の上限を書く。

## 検証したこと
- `node --test packages/docx/test/docxjs-*.test.mjs`: 23/23 pass。`packages/docx` で `node scripts/gen-contracts.mjs --check`: ok。
- 上のプローブはスクラッチのスクリプトで実行（コミットしていない）。Rust の二乗時間は #859 で扱うので対象外。
- 干渉: `packages/docx` に触れる open PR はこの PR だけ。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
