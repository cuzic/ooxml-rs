# ADR-0028 レビュー（Opus, round 4）

対象: plan/pptx-template @ f39e4380dc6654e72e4c214114c31773b88f7a0e

## 結論（先に）
revision 4 は round 3 の M1・m1・m2・m3・n1 に規則として応えている。
空文字列の item を validate で拒否する方針は、docxtemplater との食い違いを閉じる。strict なデータで偽になる item scope は、`TextList` の `""` しかないからである。
ただし、その手段として schema に入れた `"minLength": 1` は、この ADR の利用者である Claude の structured outputs が対応していない keyword である。§6 が「structured-output modes が拒否するもの」を schema から避けている方針と矛盾する。
`TextList` を持つすべてのテンプレートで、schema がそのまま使えなくなるおそれがある（M1）。converged: no（Major 1）。

## 前ラウンドの解消状況
- M1（`TextList` の空文字列 item で外側の名前が `""` になる）: 挙動としては解消。§2.2 step 7 で `""` の item を validate が拒否する。
  strict なデータ型（string / boolean / array / object）で docxtemplater の scope が偽になる値を、型ごとに確かめた。
  - `ObjectList` の item は object なので、空でも真である。field の値が `""` でも、その名前の lookup は正しく `""` を返す。ほかの名前は `hasOwn` が偽になり、外側へ進む。
  - `Bool` の `true` は直前の scope を積み直す。`false` に対する `^` も同じ scope を積む（round 3 で確認済み）。`Bool` の値そのものは scope にならない。
  - `TextList` の item は string である。偽になるのは `""` だけで、`"0"` や `" "` は真である。真の string の上の lookup は `length` と数字の名前を除いて `undefined` になり、外側へ進む。この例外は step 8 が解析エラーにしている。
  - list の中に list を直接入れる型は無い（`dot` と properties の併用は step 4 のエラー）。
  したがって、validate の拒否で食い違いは閉じる。残る問題は、schema での表し方（M1）と、§6 step 1 の列挙が追従していないこと（m1）である。
- m1（notes と master/layout）: 解消。§8 は比較をスライドの text body に限り、master と layout にタグを置かない fixture にすると明記した。
- m2（`para_shape` の拒否が render 時に残る）: 解消。§6 step 3 は、render が触る段落（タグ段落・directive 段落・値タグを含む段落・コピーされる段落）をすべて解析時に `para_shape` に通す。
  実装できる。`para_shape` は `write.rs` 247 行の `pub(crate) fn para_shape(p: &RawNode) -> Result<ParaShape>` で、読むだけで何も変えない。`template` モジュールは同じ crate に入るので呼べる。`replace.rs` 349 行も同じ関数を使っている。
  括弧内の `a:fld` の書き方については n1 を参照。
- m3（O5 の時期）: 解消。O5 の確認を「Before T2 starts」に移した。
- n1（文法の行）: 解消。ただし `sp*` は ABNF の書き方ではない（n2）。

## Findings

### M1（Major）: `"minLength": 1` は Claude の structured outputs が対応していない keyword である。§6 の「structured-output modes が拒否するものは使わない」と矛盾する
- 根拠:
  - Claude API の structured outputs（JSON outputs と strict tool use）の JSON Schema の制限では、string の制約（`minLength`、`maxLength`）は **Not supported** になっている。
    Python と TypeScript の SDK は、対応していない制約を送る前に schema から除き、クライアント側で検証する。言い換えると、生の schema をそのまま API に渡すことは前提にしていない。
  - この ADR の利用者は Claude artifact である（§0、14 行）。§6 は「`anyOf` and `enum` rather than `oneOf` and `const`, which some structured-output modes reject」とし、schema を structured output にそのまま渡せる形にしている。
    ページが `schema` を SDK を通さずに渡すと、`TextList` を 1 つでも含むテンプレートの schema は拒否されうる。少なくとも、制約は守られない。
  - O5 の事前確認は property 名だけを対象にしている。拒否されたときの手当ても ASCII の別名だけで、keyword の拒否には何もしない。
  - 正しさは validate の拒否が守るので、schema から `minLength` を除いても step 7 の目的は損なわれない。
- 修正案: `TextList` の item の schema は `{"type":"string"}` のままにし、空文字列の禁止は validate（`DataError` の code を決める）、item の `description`（例:「空文字列は不可」）、`buildPrompt` の 1 文で伝える。
  あるいは、O5 の事前確認に `minLength` を含む schema を加え、拒否されたら schema から除く規則を書く。どちらでも、§6 の schema の例をそれに合わせる。

### m1（Minor）: §6 step 1 の validate の列挙に、空文字列の `TextList` item が入っていない
- 根拠: step 1 は「unknown layout, missing key, …, an empty `slides` list, a template problem of kind error」を列挙しているが、step 7 の新しい拒否はここに無い。`DataError` の `code` も決まっていない。
- 修正案: step 1 に「an empty string in a text list」を加え、`DataError.code` を決める。T2 の受け入れ試験には、`Err` で何も変わらないことを含める。

### n1（nit）: §6 step 3 の括弧内の `a:fld` は、`para_shape` の検査項目ではない
- 根拠: `para_shape` は `a:fld` を受け付ける（`ParaShape::fields` に数えるだけ）。`a:fld` を拒否するのは `remove_paragraph` の `FieldInParagraph` と、§2.1 のコピー検査である。
  文字どおり読むと、`a:fld` を含む値タグの段落も解析エラーに見える（過剰拒否）。`replace.rs` は field を含む段落の値の置き換えを扱える。
- 修正案: 「`a:fld` in removed or copied paragraphs (§2.1)」と、`para_shape` が拒否するもの（`mc:AlternateContent` や未知の子、順序の乱れ）を分けて書く。

### n2（nit）: §3 の文法の `sp*` は ABNF ではない
- 根拠: ほかの行は ABNF（`*( "." name )`）で書いている。`sp` も定義されていない。IME の全角空白（U+3000）を含むかどうかも読み取れない。
- 修正案: `*WSP` と書き、全角空白を含めるかどうかを 1 文で決める。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 2）
