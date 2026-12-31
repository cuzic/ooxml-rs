# PR #871 レビュー（Opus, round 2）

対象: loop-du3 @ 3018ec9d9f1fe9d6d6dbfbf72733e21d8d6acab8

## 結論（先に）
M1 は挙動で解消した。node の d.ts は `Promise<Buffer>`、browser は `Promise<Uint8Array>` を返し、全クラスにブランドが付き、
`ci-node.sh` の tsc 段（nodenext と bundler）が手で入れた型の変異 9 個のうち 8 個で落ちる。m2 の no-op 値は上流 docx 9.21.0 と一致する。
新しい Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。TypeScript 5.9.3 と `@types/node` 22.20.5 で `imports.mts` と `imports-node.mts` が両モードで通る。変異の結果は下の表。
- m1: 解消。ADR の note は「拒否」と `packerRefusedArgs` に揃った。
- m2: 解消。上流 `packer.ts` の `convertPrettifyType` は `false` を `undefined` に変える。`PrettifyType.NONE` は `""` で、
  `indent: ""` は字下げ無しになる。`overrides` の既定値は `[]` である。受け付けるのはこの 3 値と `undefined` だけで、
  `'x'` と要素の有る配列は引き続き拒否する（テストあり）。
- m3: 解消。`blob.type`、`Buffer.isBuffer(chunk)`、`Date` を固定した 2 回の pack のバイト一致を検査している。
- n1, n2: 解消。

### tsc 段への手書き変異（d.ts を書き換え、`ci-node.sh` と同じ 2 つの tsc を実行）
| 変異 | 結果 |
| --- | --- |
| node `toBuffer` → `Promise<any>` | 落ちる（nodenext） |
| node `toBuffer` → `Promise<Uint8Array>` | 落ちる（nodenext） |
| node `toBuffer` → round 1 の条件型 `NodeBuffer` | 落ちる（nodenext） |
| ブランドを全部外す / `Document` だけ外す | 落ちる（両方） |
| `Prettify` → `boolean \| string` | 落ちる（bundler） |
| `Overrides` → `readonly unknown[]` | 落ちる（bundler） |
| node `toStream` の prettify → `unknown` | 落ちる（nodenext） |
| browser `toBuffer` → `Promise<any>` | **残る**（m1） |

## Findings

### m1（Minor）: browser 側の `toBuffer` が `any` に退化しても型テストが落ちない
- 根拠: `docxjs.d.ts` の browser 用 `toBuffer` を `Promise<any>` にしても両モードとも通る。
  `imports.mts` の `const bytes: Uint8Array = await …` は `any` を受け入れる。`const wrong: string = Packer.toBuffer(doc)` は
  Promise と string の不一致で落ちるだけで、中身の型は見ていない。node 側にある `buf.nonexistent()` 型の負例が browser 側に無い。
- 修正案: `imports.mts` に `// @ts-expect-error` 付きで `(await Packer.toBuffer(doc)).nonexistent()` を足す。

### nit
- `ci-node.sh` は `typescript@5.9.3` と `@types/node@22.20.8` を完全一致の版で入れる。lockfile は無い（`--no-package-lock`）ので、
  推移依存の `undici-types` は固定されない。pptx の `ci-node.sh` も同じ方式（`typescript@5.9.3`、lockfile 無し）なので、揃ってはいる。
  round 1 の修正案にあった lockfile での固定は採られていない。

## 確認したこと（問題なし）
- CI の `DOCX package tests (Node 26)` は成功した。28 tests、pass 28、skip 0。tsc 用の `npm install` の後も `set -e` のまま
  ステップが成功しており、tsc は実際に走っている。レビュー時点で 14 件中 8 件が pass、6 件が pending（docx に関係しない
  xlsx、pptx、python、Rust のジョブ）、fail は 0。
- ほかの open PR とは、`packages/docx/` と ADR-0038 のどちらでもファイルが重ならない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
