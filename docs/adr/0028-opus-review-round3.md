# ADR-0028 レビュー（Opus, round 3）

対象: plan/pptx-template @ b8415b4a65520a046c7e7ae7f929f818c025b38d

## 結論（先に）
revision 3 は round 2 の M1 に §2.2 step 6（shadowing check）で応え、round 2 の反例は解析エラーになった。
m1〜m8・n1・n2 も規則として入っている。
ただし、step 6 の結論「With strict data, steps 1–6 make our lookup and docxtemplater's agree on every accepted template」は、
`TextList` の item が空文字列のときに成り立たない。docxtemplater 3.71.1 の既定パーサは、偽になる scope ではその scope 自身（`""`）を返す。
そのため、item が `""` の回では、外側の名前がすべて `""` に解決される。strict なデータでも `Ok` のまま文字が食い違い、§8 の意図した差分にも入らない（M1）。
ほかは Minor 3 件と nit 1 件で、converged: no（Major 1）。

## 前ラウンドの解消状況
- M1（経路上で最も外側を選ぶ解決が docxtemplater と食い違う）: 例の形は解消した。step 6 は、ObjectList の item scope を内側から外側へたどり、最初にその名前を field に持つ scope が step 2 の解決先と違えば解析エラーにする。round 2 の反例（top の `tags{name}` と `chapters` の中の `tags`）はエラーになる。
  docxtemplater 3.71.1 の `scope-manager.js` を読んで確かめた。`true` の Bool section は `last(this.scopeList)`（いま最も内側の scope）をもう一度積む（`loopOverValue` 194–195 行）。偽の値に対する `^` も同じ scope を積む（179–181 行）。どちらも探索の結果を変えないので、step 6 の chain に ObjectList の item だけを入れるのは正しい。
  `(bool)` のヒントで scope にしない扱い、深さの違う場所での同名 section の再利用、`^` section、notes と slide で 1 つの木にすることも、strict なデータでは結果が一致する。
  一致しないのは `TextList` の item が空文字列の場合だけである（新しい M1）。
- m1（`length`・数字だけの名前、開き側の無い `}}`）: 解消（step 7）。ただし、同じ種類（値そのものから引く）の 3 つ目のケースが M1 である。
- m2（render 時の拒否の列挙）: 一部解消。id の枯渇は列挙され、`a:fld` を含むタグ段落・directive 段落は解析エラーになった。ほかにも、`para_shape` の構造検査で拒否される経路が残る（m2）。
- m3（書き損じた directive）: 解消。warning として報告し、全角括弧とコロン前の空白は受け付ける。文法の行が追従していない点は n1。
- m4（section list・`show`・`HiddenSlides`）: 解消。`p:ext` ごと除き、`p:extLst` が空になればそれも除く。除くのは複製の前で、解析も同じ除去後のパッケージで検査する。`HiddenSlides` も合わせ、Section Zoom と Summary Zoom は解析エラーにした。
  `delete_slide` は非表示のスライドを消すと `HiddenSlides` を 1 減らす（`slides.rs` 670 行。`bump` は 0 で止まる）。これで最終値が 0 になることも確かめた。
- m5（§6 の FieldType のコメント）: 解消。コメントは §2.2 に合わせ、「Types come from §2.2」に置き換えた。
- m6（別の bytes での render）: 解消。SHA-256 を保持し、違えば `TemplateMismatch` にする。`sha2` は既に `ooxml-pptx` の依存にある。
- m7（局所性の試験）: 解消（T1・T3 の Scope）。
- m8（日本語の property 名）: O5 として計画に入った。時期の問題は m3。
- n1（`\v`）: 解消（§4 で validation が拒否する）。
- n2（`{{x}}` と `{{^x}}` の組み合わせ）: 解消（v1 の制限として明記）。

## Findings

### M1（Major）: `TextList` の item が空文字列だと、docxtemplater はその回の外側の名前をすべて `""` に解決する。step 6 の「accepted なテンプレートでは一致する」が成り立たない
- 根拠:
  - docxtemplater 3.71.1 の `js/doc-utils.js` の既定パーサ:
    ```js
    get(scope) {
      if (tag === ".") return scope;
      if (scope) { if (hasOwn(scope, tag)) return scope[tag]; return undefined; }
      return scope;          // scope が "" なら "" を返す
    }
    ```
    `scope-manager.js` の `_getValue` が外側の scope へ進むのは、`result == null` のとき（72 行）だけである。`""` は null ではないので、探索はそこで止まる。
    `loopOverValue` は配列の各要素を、空文字列でもそのまま `createSubScopeManager` で積む（183–188 行、`loop.js` 380 行）。
  - 反例（1 枚のスライド、すべて §2.2 で受け付けられる）:
    ```
    {{unit}}
    {{#items}}{{.}}（{{unit}}）{{#vip}}★{{/vip}}{{/items}}
    {{#vip}}VIP{{/vip}}
    ```
    推論は `unit: Text`、`items: TextList`、`vip: Bool` になる（`unit` と `vip` は top で直接使われるので top に解決され、`items` は dot だけを持つ）。
    step 6 の chain に ObjectList の item は無く、step 7 の名前にも当たらない。strict なデータは `{"unit":"円","items":["a",""],"vip":true}`。
    ours の 2 行目は `a（円）★（円）★`、docxtemplater の 2 行目は `a（円）★（）` になる。
    item が `""` の回は、`{{unit}}` が `""` になる。`{{#vip}}` も `""`（偽）を引くので描画されない。`{{^vip}}` を使うと逆に描画される。
  - §4 は空文字列を正当な値として扱っている（「an empty string leaves an empty run」）。schema の `TextList` は `{"type":"string"}` なので、モデルが空の箇条を返すのは普通に起こる。
    この差は §8 の意図した差分のどれにも当たらない。O4 の「ours changes to match」とも、step 6 の結論とも矛盾する。
- 修正案: `TextList` の item に `"minLength": 1` を付け、validate で空文字列の item を拒否する。`(list)` ヒントのフィールドも同じにする。
  あるいは、§8 の意図した差分に「`TextList` の空文字列の item の中では、外側の名前を docxtemplater は `""` に解決する」と加える。
  どちらの場合も、step 6 の結論にこの条件を書き、反例を §2.2 の表（T2）と §8 の差分テストの fixture に入れる。

### m1（Minor）: docxtemplater は notes を描画せず、master と layout のタグは描画する。§8 の差分テストと O4 がこれを除いていない
- 根拠: `js/filetypes.js` の pptx の対象は、slide・slideMaster・slideLayout・presentation の content type だけで、notesSlide は入っていない。
  そのため、notes のタグと directive は、docxtemplater の出力にそのまま残る。逆に、master と layout の `{{x}}` は docxtemplater が描画する（`nullGetter` が throw する設定なら失敗する）。ours は §1 でこれを見ない。
  §2.2 は notes のタグを field として受け付けるので、notes を含む fixture は §8 の比較で必ず食い違う。O4 を文字どおり読むと、ours が notes の描画をやめることになる。
- 修正案: §8 の比較対象をスライドの shape に限り、notes は比較しないことを明記する。意図した差分に「notes は ours だけが描画する」「master と layout のタグは ours では描画しない（差分テストの fixture には置かない）」を加える。

### m2（Minor）: 解析では通るのに render 時に `para_shape` が拒否する段落が残っている（§6 step 3 の「what remains is a count」の漏れ）
- 根拠: `remove_paragraph`（`write.rs` 845–858 行）と、値の置き換え（`replace.rs` 349–352 行）は、どちらも `para_shape` を通す。
  `para_shape` の `ordered`（`write.rs` 247–258 行）は、`a:pPr`/`a:r`/`a:br`/`a:fld`/`a:endParaRPr` 以外の子と、順序の乱れを `UnsupportedContent` で拒否する。
  たとえば、段落の中にある `mc:AlternateContent`（インラインの数式 `a14:m`）がこれに当たる。
  §1 が解析エラーにするのは「mc:AlternateContent の中の shape」で、段落の中の `mc:AlternateContent` ではない。§2.1 のコピー検査も、コピーされる段落だけを見る。
  そのため、上のような子を持つタグ段落（`{{#x}}` だけの段落）、notes の directive 段落、値タグを含む段落は、解析で通っても render で `Err` になる。結果は bytes を返さないので安全側だが、step 3 の分類と JS 側の報告が誤る。
- 修正案: 解析で、値タグを含む段落・タグ段落・directive 段落のすべてに `para_shape` の検査（`check_duplicate_paragraph` と共有する read-only の検査）を当て、解析エラーにする。T2 の受け入れ試験に 1 つ入れる。

### m3（Minor）: O5 の確認が T4 のゲートにあるが、schema とデータの形は T2 で確定して先に渡される
- 根拠: §9 は「T2 can be sent earlier: `analyzeTemplate`'s output shape is fixed there」とする。一方、O5 で ASCII の別名（`f1`, `f2`, …）が必要になると、schema の property 名、`Data::from_json`、DataError の JSON Pointer の経路、`buildPrompt` が変わる。
- 修正案: O5 の確認を T2 の前（あるいは T2 の受け入れ条件）に移す。あるいは、T2 で別名の option を最初から持たせる。

### n1（nit）: §3 の文法の行が、受け付ける形に追従していない
- 根拠: `directive = key [ " (" type ")" ] ( ":" / "：" ) value` の行は、半角括弧と空白 1 つだけを書いている。直後の箇条は、`（bool）` とコロン前の空白を受け付けるとしている。
- 修正案: 文法の行を箇条に合わせる（`*WSP ( "(" / "（" ) type ( ")" / "）" ) *WSP`）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
