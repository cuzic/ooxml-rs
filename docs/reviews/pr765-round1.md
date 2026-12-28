# PR #765 レビュー（Opus, round 1）

対象: fix/xlsx-750-empty-v @ 11930eaa0673655ca5e905179be73a55bc65982d

## 結論（先に）
空の `<v>` を `0`/`false` にしなくなった。ExcelJS 4.4.0 の挙動と照らすと、`t="str"` の数式だけ例外にしている点がずれている（Minor）。
データを壊す経路は無い。converged: yes（Blocker 0 / Major 0 / Minor 1）。

## Findings
### m1（Minor）: `t="str"` の数式セルの空の `<v>` を `result: ''` にしている（ExcelJS は result なし）
- 根拠: ExcelJS 4.4.0 `lib/xlsx/xform/sheet/cell-xform.js` `parseClose('c')`（L349–362）は、数式セルでは `if (model.value)` のときだけ `result` を作る。空の `<v></v>` は sax のテキストイベントが無いので `model.value` は `undefined` で、`t` に関わらず `result` は付かない。数式でない `t="str"` の空の `<v>` も `model.value === undefined` で値なし（L363 以降に入らない）。PR の `kind !== 'str'` の例外と、テストの `{ formula: '"x"', result: '' }` はこれと違う。
- 修正案: 例外を `inlineStr`（`<v>` ではなく `<is>` から来る）だけにし、テストの期待値を `{ formula: '"x"' }` にする。PR 本文の「ExcelJS の挙動は未確認」を上の出典で置き換える。

## 確認したこと（問題なし）
- 非ストリームの読み取りは #749 の Rust 経路を通る。ほかに `Number(` で `<v>` を読む箇所は無い。
- 変異（修正前の reader に戻す）で新しい assertion が落ちることは作者が確認している。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1）
