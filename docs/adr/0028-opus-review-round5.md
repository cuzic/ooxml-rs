# ADR-0028 レビュー（Opus, round 5）

対象: plan/pptx-template @ 21d19a02db2353f098e6349a5612b28ea406ed9f

## 結論（先に）
revision 5 は round 4 の M1・m1・n1・n2 をすべて解消した。
schema の例が使う keyword（`type`、`properties`、`required`、`additionalProperties: false`、`items`、`anyOf`、`enum`、`description`）は、
Claude の structured outputs の現行文書（platform.claude.com「Structured outputs」の JSON Schema limitations）でどれも対応している。
`anyOf` は `type` や `properties` と同じ schema object に置かれていないので、文書にある `anyOf` の制限にも当たらない。
残るのは、対応していない keyword の列挙の事実誤り（m1）と、O5 の確認範囲（m2）などの Minor と nit だけである。converged: yes（Major 0）。

## 前ラウンドの解消状況
- M1（`minLength` が structured outputs で使えない）: 解消。§2.2 step 7 は空文字列の item を validate の `EmptyListItem` で拒否し、schema には `description` と `buildPrompt` の文だけを置く。
  §6 の例から `minLength` と `minItems` が消えた。§4 の single-line も `pattern` をやめ、`LineBreakInSingleLine` と `description` にした。どちらも validate で守られるので、正しさは変わらない。
- m1（step 1 の列挙と code）: 解消。step 1 に空文字列の item と `\v` が入り、9 個の `DataError.code` が決まった。
  §2.2 step 7 の `EmptyListItem`、§4 の `LineBreakInSingleLine`、§4 の XML 不可文字と `\v`（`InvalidChar`）は、step 1 の列挙と合っている。
  `TemplateMismatch` などの render 時の拒否は validate の code ではなく、別の経路として書き分けられている。
- n1（`para_shape` と `a:fld`）: 解消。`a:fld` は `para_shape` の括弧から外れ、拒否は §2.1 のコピー検査と、タグ段落・directive 段落の削除（`remove_paragraph` の `FieldInParagraph`）に限られた。値タグを含むだけの段落は拒否しない。
- n2（文法の `sp*`）: 解消。`*sp` と書き、`sp = U+0020 / U+3000` を定義した。全角空白を含めることが読み取れる。

## Findings

### m1（Minor）: §6 は `pattern` と `minItems` も「structured outputs が対応しない」としているが、現行文書では対応している
- 根拠: §6（450–453 行）は「no value constraints (`minLength`, `pattern`, `minItems`, …), which Claude's structured outputs do not support」と書いている。
  現行文書の Supported features には「Array `minItems` (only values 0 and 1 supported)」があり、`pattern` は簡単な正規表現（`^...$`、文字クラス、量指定子）なら対応している。
  対応していないのは `minLength`/`maxLength`、数値の制約、`minItems` の 2 以上などである。
  設計（値の規則は validate に一本化する）はこのままでよい。理由の書き方だけが事実と違う。
- 修正案: 「`minLength` is not supported, and `pattern`/`minItems` are kept out so that validation is the single place for value rules」のように、理由を分けて書く。

### m2（Minor）: O5 の事前確認は property 名しか見ず、schema の複雑さの上限を確かめない
- 根拠: 文書の Schema complexity limits には、明示の上限（union を使う parameter は全 schema で 16、optional は 24）のほかに、compiled grammar の内部上限があり、超えると 400「Schema is too complex for compilation」になる。
  この ADR の schema は optional が 0（すべて `required`）で、`anyOf` は `slides.items` の 1 か所だけなので明示の上限には当たらない。
  ただし layout の数と `ObjectList` の入れ子に比例して grammar が大きくなる。O5（578–582 行）は日本語名の fixture を送るだけで、大きいテンプレートを試さない。拒否されたときの手当ても ASCII 別名だけである。
  validate があるので、structured outputs を使わない経路でも正しさは保てる。影響は、ページが 400 を受けたときの振る舞いが決まっていないことに限られる。
- 修正案: O5 の確認に、layout が多く入れ子の深い fixture を加える。400 のときは structured outputs なしで `buildPrompt` と validate のループに落ちる、と §7 か O5 に 1 文書く。

### n1（nit）: `enum` の大文字小文字は保証されない
- 根拠: 文書の Invalid outputs に「Structured outputs don't guarantee the capitalization of string `enum` and `const` values」とある。`layout` の `enum`（462 行）に空白を含む英語の名前があると、別の大文字で返ることがある。
  strict な validate が `UnknownLayout` で拒否し、ページのループが聞き直すので、黙った誤りにはならない。
- 修正案: layout 名の規則（tag `name` の規則）が空白を許さないなら、それで足りると 1 文書く。あるいは `UnknownLayout` の message に候補名を入れる。

### n2（nit）: `DataError.code` の `TemplateError` が、TS の `class TemplateError` と同じ名前である
- 根拠: 419–421 行の code 一覧と 493 行の `export class TemplateError extends Error`。render が投げる `TemplateError` の `errors` に、code `TemplateError` の要素が入りうる。`Data::from_json` の JSON 構文エラーの code も一覧に無い。
- 修正案: code を `TemplateProblem` などにし、構文エラーの code（例: `InvalidJson`）を加える。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
