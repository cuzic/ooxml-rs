# PR #705 レビュー（Opus, round 1）

対象: impl/pptxgenjs-js-model @ 24dac325318100b6cabe79f12048cb8354778c4c（stacked on #703）

## 結論（先に）
converged: no。Major が 1 件ある。`addText` の `line` に `addShape` 用の既定値（色 333333、幅 1pt）を当てており、
上流の `addText` が書かない罫線を黙って足す。ほかの規則（100 の境界、% は捕捉した layout、margin の順序、
pt×12700、フォント×100、色と alpha、段落分割、write の outputType、全拒否時の無記録）は上流と一致した。
`node --test packages/pptx/test/pptxgenjs-*.test.mjs` は 28 件全通過。マシン固有パスなし。

## 前ラウンドの解消状況
なし（round 1）。

## Findings
### M1（Major）: `addText` の `line` に addShape の既定値（333333 / 1pt、width 0 → 1）を適用し、上流に無い罫線を黙って出す
- 根拠: normalize.mjs の `frame()` が addText と addShape で共通。上流で既定値を入れるのは addShape
  （gen-objects.ts:679-690）と shape が LINE の addText だけ（gen-objects.ts:1030-1046）。通常の addText は
  `line = line || {}` のまま（gen-objects.ts:1062）。gen-xml.ts:505-511 は `line.width` があれば `w`、`line.color` があれば塗りを書くだけで、
  幅 0 は `<a:ln>`（w なし）。プローブ: `addText('a',{line:{}})` は `{w:12700,solid:{rgb:'333333'}}` を出す（上流は罫線なし）。
  `{line:{color:'FF0000'}}` は w=12700（上流は w 省略）、`{line:{width:0}}` は 1pt の 333333（上流は w 省略）。
  test の 343-350 行は color と width を両方与えるので、この経路を踏まない。
- 修正案: addText の `line` は color と width>0 が両方あるときだけ出し、片方だけ・空は plan で表せないので
  `{}` は罫線なし、片方だけは `UNSUPPORTED_OPTION` で拒否する。`{color}` のみ・`{width:0}`・`{}` のテストを足す。

## Minor
- m1: `write(null)` を `INVALID_VALUE` で拒否（上流は blob、pptxgen.ts:581-583）。`'array'`/`'string'`/`'text'` も拒否（安全側）。
- m2: `addText(5)`、数値文字列の `fontSize`、`fontSize: 0` を拒否（上流は受理。安全側の過剰拒否）。
- m3: addShape は `body: {}` を出すが、上流は `wrap="none" rtlCol="0"` の bodyPr を書く（gen-xml.ts:1080-1086）。文字が無いので見た目は同じ。ADR に一言あるとよい。
- m4: `#tx1` のように `#` 付きの scheme 名は上流が受理（gen-utils.ts:136 は `#` を先に除く）。こちらは拒否（安全側）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 4 / nit 0）
