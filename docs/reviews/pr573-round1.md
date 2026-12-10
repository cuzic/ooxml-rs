# PR #573 レビュー（Opus, round 1）

対象: fix/pptx-validate-all-errors @ e7284233726fc7af06394a7858a5bbd0521b1543

## 結論（先に）
#572 の目的（形の誤りとテンプレートの誤りを 1 回で返す、落とした値のキーを存在扱い、UnknownKey 優先、InvalidJson 単独）は満たしている。
`Data::from_json` と `renderPptx` は従来どおり厳格で、仕様に書かれた 2 つの変異はどちらもテストで落ちた。
ただし、同じ Pointer の誤りを 1 件にまとめる処理が **すべての誤り**にかかるため、形の誤りが 1 つも無い入力でも、テンプレートの問題（`TemplateProblem`、Pointer はすべて `""`）が 2 件目以降黙って消える。
converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: `validate_json` の重複除去が `TemplateProblem` を 1 件に潰し、形の誤りが無い入力でも `validateData` の結果が `Template::validate` より減る
- 根拠: `crates/ooxml-pptx/src/template/json/input.rs` の `validate_json` は、`decode` の誤りとテンプレート検証の誤りを合わせた全体を Pointer ごとに 1 件へまとめる。
  `validate_document` は Error 級のテンプレート問題をすべて Pointer `""` で積むため、2 件目以降が捨てられる。
  プローブ: スライド 2 枚にそれぞれ `{{a` と `{{b` を置いたテンプレート（`UnclosedTag` が 2 件）で、
  `t.validate(&Data{slides: vec![]})` は `["" TemplateProblem, "" TemplateProblem, "/slides" NoSlides]` を返す。
  `t.validate_json(r#"{"slides":[]}"#)` は `["" TemplateProblem (slide 0 だけ), "/slides" NoSlides]` を返す。
  wasm の `validate` はこの経路だけを通るので、main では JS の `validateData` が全部返していたテンプレート問題が、この PR で 1 件だけになる。
  ADR-0028 の「validate は全件を返す」に反する退行で、入力の形とは関係ない。ルートが配列のとき（`[]`）は `"" WrongType` があるので、`TemplateProblem` が 1 件も出ない。
- 修正案: まとめる対象を「形の誤りを記録した Pointer」に限る。たとえば形の誤りの Pointer 集合を作り、テンプレート側の誤りはその Pointer に当たるときだけ置き換えるか捨てる。
  そのうえで、`TemplateProblem` を 2 件持つテンプレートについて、`validate_json` が `validate` と同じ件数を返すテストを足す。

### m1（Minor）: 同じ Pointer の別種のテンプレート誤り（InvalidChar と LineBreakInSingleLine）が 1 件になる
- 根拠: 単一行フィールドに `"a\u0001\n"` を入れると、`validate` は InvalidChar と LineBreakInSingleLine の 2 件を返す。`validate_json` は InvalidChar だけを返す（プローブで確認）。
  #572 の「同じ JSON Pointer には誤りを 1 件だけ」の字面には合うが、仕様の動機は矛盾する誤りを出さないことと、往復を 1 回にすることだった。この入力では、直した後の 2 回目で LineBreak が出る。
- 修正案: M1 の修正（形の誤りとぶつかる Pointer だけをまとめる）で自然に解消する。字面どおり 1 件に保つなら、owner に確認して ADR note に明記する。

### m2（Minor）: UnknownKey のキーの下にある未対応の値にも WrongType が出る
- 根拠: `"extra":{"a":null,"b":[1]}` に対して `/slides/0/extra UnknownKey` に加え、`/slides/0/extra/a` と `/slides/0/extra/b/0` の WrongType が出る。オブジェクトリストの要素の未知キー（`points/0/zz` の下の `q:null`）も同じ。
  Pointer は別なので「1 Pointer 1 件」には反しないが、消すべきキーの中身を直させる案内になる。
- 修正案: UnknownKey を出した Pointer の子孫にある形の誤りは捨てる。またはこの挙動を ADR note に書く。

### n1（nit）: 誤りの順序
- 形の誤りが先に全部並び、テンプレートの誤りが後に続く（例: `/slides/3/layout` の後に `/slides/1/subtitle`）。決定的なので問題はないが、`limit` で切ると後ろのスライドの形の誤りが前のスライドのテンプレート誤りより優先される。ADR note に一言あるとよい。

## 確認したこと（問題なし）
- 仕様の変異 2 つを手で入れた: 「形の誤りがあればテンプレート検証を返さずに打ち切る」は 2 テストで、「未対応の値のキーを落とす」は `validates_json_shape_and_fields_together` で落ちた。
- `Data::from_json`: 誤りが 1 件でもあれば `Err` を返すので、置き換え用の値（`Value::Bool(false)`）は外に出ない。`renderPptx` の拒否と、入力のバイト列が変わらないことは Node テストで確認されている。
- layout が無い、文字列でない、`null`、重複した（`"layout":"points","layout":"x"`）、未知のレイアウトを試した。どの場合もフィールドの検証はされず、形の誤りだけが出た。矛盾する誤りは無い。
- 重複キーと未対応値の組み合わせ（`"title":1,"title":null`）は DuplicateKey 1 件になった。
- Python バインディングに pptx テンプレートの validate は無い。触っていないのは正しい。
- README の wasm-bindgen 0.2.130 は Cargo.lock と CI の固定版に一致する。`build.sh` の esbuild チェックは、パッケージディレクトリを基準にしている。
- 同じファイルに触る open PR は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
