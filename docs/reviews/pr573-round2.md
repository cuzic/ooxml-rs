# PR #573 レビュー（Opus, round 2）

対象: fix/pptx-validate-all-errors @ da9accdd261f2aa35fab616b75978cc9ad06adf4

## 結論（先に）
round 1 の M1 は直った。重複をまとめる処理は、未対応の値（数値・null など）として記録した Pointer だけに限られた。`TemplateProblem` が 2 件あるテンプレートでも、`validate_json` は `validate` と同じ結果を返す。
m1・m2・n1 も挙動と ADR note の両方で解消した。新しい Blocker と Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`merge_errors` が置き換えや破棄をするのは、`ShapeErrors::unsupported` に記録した Pointer に当たるテンプレート誤りだけになった。新しいテスト `json_validation_preserves_all_template_problems` は `[]` 入力（`"" WrongType` に続いて `TemplateProblem` 2 件）も確かめている。
- m1: 解消。`InvalidChar` と `LineBreakInSingleLine` の 2 件が返る（テストを追加）。
- m2: 解消。UnknownKey の子孫にある未対応の値の誤りは出ない。オブジェクトリストの要素のキー `extra/~`（`~1~0` にエスケープされる）でも確かめた。
- n1: 解消。順序と `limit` の関係を ADR note に書いた。

## Findings

### m1（Minor）: UnknownKey の子孫にある DuplicateKey は残る
- 根拠: `"extra":{"a":1,"a":2}` に対して `/slides/0/extra/a DuplicateKey` と `/slides/0/extra UnknownKey` の 2 件が出る。m2 で抑えたのは未対応の値だけで、重複キーは対象外。消すべきキーの中身を直させる案内になる点は m2 と同じだが、ADR note は「unsupported-value diagnostics」と範囲を正しく書いているので、文書と挙動は一致している。
- 修正案: follow-up で、UnknownKey の子孫にある DuplicateKey も捨てる。いまのままでも誤りではない。

## 確認したこと（問題なし）
- プローブ（`validate_json`、points テンプレート）:
  - `"title":null,"title":"a"`、その逆順、`"zz":null,"zz":null`、`"extra":null,"extra":"x"` は DuplicateKey 1 件。WrongType、UnknownKey、MissingKey は重ならない。
  - `"extra":1` は UnknownKey 1 件。`"title":1` は WrongType 1 件で、title の MissingKey は出ない。
  - `"points":[null,{"head":null}]` は `points/0 WrongType`、`points/1/head WrongType`、`points/1/details MissingKey` の 3 件。元のインデックスを保つ。
  - `{"layout":"nope","x":null}` は `/x WrongType` と UnknownLayout。`[null,{"layout":"points"}]` にルートの未知キーを足した入力は、形の誤りと 2 枚目の MissingKey がそろって出る。
- 手書きの変異 3 つ（祖先 UnknownKey の判定を外す、重複キー Pointer の破棄を外す、UnknownKey と MissingKey による置き換えを外す）は、どれも `tests/template.rs` で落ちた。
- `cargo test -p ooxml-pptx --all-features --test template`: 64 件すべて通過。CI は head da9accdd で全緑。
- 同じファイルに触る open PR は無い（#497、#276、#196 は pptx に触れていない）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
