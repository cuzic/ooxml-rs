# PR #705 レビュー（Opus, round 2）

対象: impl/pptxgenjs-js-model @ 99e3acdae5eddb1aa4aaeb36ff6fa74415d6441a（stacked on #703）

## 結論（先に）
converged: yes。round 1 の M1 と m1, m2, m4 は上流と一致する形で直っている。m3 は挙動が正しいことを確認した。
新しい Blocker/Major はない。`node --test packages/pptx/test/pptxgenjs-*.test.mjs` は 34 件全通過。

## 前ラウンドの解消状況
- M1: 解消。`outline()` が addShape だけに既定値（333333 / 1pt、幅 0 は 1）を当てる（gen-objects.ts:679-690 と一致）。
  addText は上流 gen-objects.ts:1062（`line = line || {}`）と gen-xml.ts:505-511（幅と色を別々に出す）に合わせ、
  空・未指定は罫線なし、片方だけ・幅 0 は `UNSUPPORTED_OPTION` で拒否する（plan v1 が両方を要求するため。安全側）。
- m1: 解消。`write(null)` は blob（pptxgen.ts:581-583）。`STREAM` は完全一致のときだけ nodebuffer。
  pptxgen.ts:552-554 は `outputType === 'STREAM'` で `generateAsync({type:'nodebuffer'})` を返すので、
  こちらの `Buffer.from(bytes)` と型が一致する（圧縮の有無は ZIP の中身が変わるだけで型は同じ）。
  `stream()` 経由（pptxgen.ts:568-573）も同じ分岐。
- m2: 解消。数値の text は `String(raw || '')`（slide.ts:242、gen-xml.ts:1202-1211 と同じく 0 は空）、
  数値文字列の fontSize は受理、数値 0 は既定値扱い。
- m3: 変更なし。上流は shape の text が null なので本文自体を出さない（gen-xml.ts:1160 の経路。コメントで説明あり）。問題なし。
- m4: 解消。`#` を先に 1 つ除いてから scheme を判定（gen-utils.ts:136 と一致）。

## 新規の指摘
JSZip の主張（`lib/object.js:330-342` が型を小文字化、`lib/support.js:3-12` の型一覧、`binarystring` は内部で `string`）:
ローカルにあるのは 3.10.2（`/home/cuzic/spacely/nov18/node_modules/jszip`）で、コメントの 3.10.1 ではないが、
該当箇所の行番号と内容は一致した。`array`/`string`/大文字小文字違いの受理は正しい。`text` や小文字の `stream` は
上流も `checkSupport` で投げるのでこちらの拒否と一致する。

- n/a Blocker, Major なし。
- m5（Minor）: `write('')` と `write({outputType:''})` は上流では falsy で blob（pptxgen.ts:581）だが、こちらは拒否する。
  安全側の過剰拒否で、直さなくてよい。
- m6（Minor）: `{line:{width:0}}` だけの addText は上流では罫線なしで通るが、こちらは `UNSUPPORTED_OPTION`。
  安全側。ADR か PR 本文に一言あるとよい。
- m7（nit 相当）: コメントの JSZip バージョン（3.10.1）と、確認できた版（3.10.2）が違う。意味は変わらない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
