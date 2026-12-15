# ADR-0028 レビュー（Opus, round 2）

対象: plan/pptx-template @ d3faeefbde632c241b4c56bf17ba870a50dda427

## 結論（先に）
revision 2 は round 1 の 6 件の Major をすべて規則として扱っており、M1・M2・M3・M5・M6 は書かれた規則で解消している。
ただし、M4 に応えた §2.2 の名前解決（「タグの経路上で、その名前を直接使う最も外側の scope」）は、
同じ section 名を入れ子の深さが違う場所で再利用すると、docxtemplater の scope chain と違う値を選ぶ。
strict なデータでも、§8 の意図した差分に入らない食い違いが出て、O4 と矛盾する（M1）。
ほかは Minor と nit だけで、converged: no（Major 1）。

## 前ラウンドの解消状況
- M1（docxtemplater 互換の主張）: 解消。タグ内の空白は解析エラーになり（§1）、paragraph section は「段落のテキストがタグと完全一致」の場合だけにした（§2.1）。
  互換の設定に `linebreaks: true` を加え（§8）、空の `a:p` を残すことを意図した差分として列挙した。docxtemplater 3 の `js/modules/loop.js` も確認した。
  `getOffset`/`hasContent` は、タグ以外のテキスト（空白を含む）がある段落を消さず、ADR の条件と一致する。
- M2（値の再展開）: 解消。§4 の「One pass, from the analysis」で、値を再走査しないこと、directive 段落の除去を値の挿入より前に行うことを定め、T3 の受け入れ試験にした。
- M3（ノートの directive が広すぎる）: 解消。key は、そのスライドのタグで使われている名前に限った。値にタグを含む directive は解析エラーにした。
  残る問題（書き損じた directive が黙って普通のテキストとして残る）は m3。
- M4（型推論の未定義ケース）: 規則と表は揃った。ただし、名前解決規則の根拠（「strict なデータでは、外側の scope が持つ key を item は持たない」）が一般には成り立たない（新しい M1）。
- M5（render 時の拒否が事前検査から漏れる）: 主な経路は解消した。改行の可否は single-line 判定に、削除時の拒否は `check_delete` とテンプレート同士のリンクのエラーに、コピー時の拒否は §2.1 のコピー検査で扱う。
  自分自身へのスライドジャンプ（A→A）は入力の `check_delete` では見えないが、§5 の「template slide to a template slide」に含まれる。
  ほかのテンプレートスライドへのジャンプ（A→B）は、入力の `check_delete(B)` が既に拒否する（`slides.rs` 590–602 行）。
  「step 2 の Err はすべてバグ」という主張から漏れる経路が残る（m2）。
- M6（snapshot が実装できない）: 解消。render を bytes → bytes にし、内部に専用の `Presentation` を開くので、呼び出し側の状態は残らない。
- m1（inline section の `a:fld`）: 解消（§2.1）。
- m2（非表示テンプレート、section）: 解消。`show` を消し、`p14:sectionLst` を除く。付随する問題は m4。
- m3（`validateData` の二重実装）: 解消（Wasm 経由で 1 実装）。
- m4（CSP と Wasm）: 解消。T4 のマージ前ゲートと、相対 URL のビルドを入れた。
- m5（`{{` のエスケープ）: 解消（v1 の制限として明記）。
- n1（`enum` に `type`）: 解消。

## Findings

### M1（Major）: §2.2 の「経路上で最も外側」という解決は、section を再利用すると docxtemplater と違う値を選ぶ（strict なデータで `Ok` のまま文字が食い違う）
- 根拠:
  - §2.2 規則 4 は、同じ scope に解決される `#` の出現をまとめて 1 つの section として型を決める（表の 6 行目と 8 行目）。
    そのため、section の property は、別の場所にあるその section の出現からも入る。一方、規則 2 は「そのタグの構文上の経路」だけを見る。
    規則 2 の根拠として書かれた「with strict data, an item never has a key that an outer scope provides」は、この 2 つが同じ集合を見るときにしか成り立たない。
  - 反例（1 枚のスライド）:
    ```
    {{#tags}}{{name}}{{/tags}}                         ← top レベル
    {{#chapters}}{{name}}: {{#tags}}{{name}}{{/tags}}{{/chapters}}
    ```
    1 行目から、`name` は `tags` の field になる（`tags` の中で直接使われ、top では使われない）。
    2 行目の `{{#tags}}` は top の `tags` に解決される（top で直接使われている）。
    内側の `{{name}}` の構文上の経路は top → chapters → tags で、`name` は `chapters` で直接使われているので、規則 2 では `chapters` の item に解決される。
    推論される型は `tags: ObjectList{name}`、`chapters: ObjectList{name}` で、strict なデータは
    `{"tags":[{"name":"T"}],"chapters":[{"name":"C"}]}`。
    ours は 2 行目を `C: C` と描画する。docxtemplater は、内側の `tags` の item を scope に積む
    （`scope-manager.js` の `loopOverValue` → `createSubScopeManager`）。`_getValue` は内側から探すので、
    `hasOwn(tags_item, "name")` が真になり、`C: T` と描画する。
  - この差は §8 の意図した差分（strict、空の `a:p`、single-line、タグ内の空白）のどれにも当たらない。O4 の「ours changes to match」とも矛盾する。
    表の 8 行目（`b` を a の中と top で再利用する）は、規則 2 がこの形を許すことを示しているのに、表は property を持つ場合を試していない。
  - あわせて、「scope」が section の出現ごとのものか、解決先ごとにまとめたものかを、規則 1・2 は定めていない（規則 4 の括弧書きから「まとめたもの」と読むしかない）。
- 修正案: 名前解決を、構文上の経路ではなく実行時の scope chain（経路上の各 `#` section を、それが解決される scope の item に置き換えた列）で定義する。
  そのうえで、「名前 n が scope S に解決されるが、chain 上で S より内側にある scope T も n を field に持つ」場合を解析エラーにする
  （内側を優先する docxtemplater と結果が変わる唯一の形）。反例を §2.2 の表と T2 の受け入れ試験に入れ、§8 の差分テストの fixture にも 1 つ入れる。

### m1（Minor）: §8 の差分テストで食い違う、意図した差分に無いケースがほかに 2 つある
- 根拠:
  - docxtemplater の既定パーサは `hasOwn(scope, tag)` で値を引く（`doc-utils.js` 25–40 行）。`TextList` の item（文字列）は、own property として
    `length` と `"0"`・`"1"`…を持つ。`{{#items}}{{.}}（{{length}}）{{/items}}` で、`length` を top でも使うと、ours は top の値を描画する。
    docxtemplater は、その item の文字数を描画する。
  - 開き側の無い `}}`（`a }} b`）を、ours は普通のテキストとして扱う（§1 が扱うのは `{{` だけ）。docxtemplater は unopened tag のエラーにする。
- 修正案: `length` と数字だけの名前は解析エラーにするか、意図した差分に加える。開き側の無い `}}` は解析エラーにする。

### m2（Minor）: 「analysis and validation cover every refusal」（§6 step 3）から漏れる、データに依存する拒否が残る
- 根拠:
  - スライドの枚数: `next_slide_id` は上限を超えると `SlideIdsExhausted` を返す（`slides.rs` 333–335 行）。`p14:creationId` も +1 ずつ増えて `CreationIdsExhausted` になりうる（`slides.rs` 798 行と 818 行）。
    どちらも `slides` の件数で決まり、validate は見ない。
  - 段落の除去: `remove_paragraph` は `a:fld` を含む段落を `FieldInParagraph` で拒否する（`write.rs` 845–862 行）。
    キャッシュ文字列が空の `a:fld` を含むタグ段落や、`a:fld` を含む notes の directive 段落は、§2.1 と §3 の完全一致・directive の条件を満たすが、§2.1 のコピー検査の対象にならない。
  - どれも、結果は「bytes を返さない Err」なので安全側。ただし、「バグ」と分類すると JS 側の報告を誤る。
- 修正案: validate で残りの id 空間と `slides` の件数を比べる。タグ段落と directive 段落にも `remove_paragraph` の検査を当てる。
  あるいは、step 2 の Err を「バグ、または上の列挙」と書き直す。

### m3（Minor）: 書き損じた directive は黙って普通のノートとして残り、ヒントや説明が効かない
- 根拠: §3 の文法は、`" ("`（半角空白 1 つと半角括弧）と `:`/`：` だけを受け付ける。`title(bool): …`、`has_date （bool）： …`（IME の全角括弧）、`layout : cover`（コロンの前に空白）は directive にならない。
  これらは普通のテキストとして全コピーのノートに残り、警告も出ない。型ヒントが落ちると、スキーマが変わる（`has_date` が `ObjectList{date}` になる）。
- 修正案: 使われている名前・`layout`・`description` で始まり、空白や全角・半角の括弧を挟んでコロンが続く段落を、warning の Problem として報告する。

### m4（Minor）: section list と `show` の後始末が半端になりうる
- 根拠:
  - `p14:sectionLst` だけを除くと、`p:ext uri="{521415D9-…}"` が空で残る。`CT_Extension` の `xsd:any` は minOccurs 1 なので、スキーマに合わない。
    また、section を ID で参照する Section/Summary Zoom がテンプレートにあると、その参照がぶら下がる（`sld_id_reference` は `sldId` 属性しか見ない）。
  - `duplicate_slide` は、非表示のテンプレートをコピーすると `docProps/app.xml` の `HiddenSlides` を +1 する（`slides.rs` 865–869 行）。
    コピーの `show` を後から消しても、この数は戻らない。
  - section list を最後に捨てるのに、`duplicate_slide` は section の不整合（`UnsupportedSections`/`SectionsInconsistent`）と `p:showPr/p:sldRg`（`ShowRangeByPosition`）で拒否する。
    そのため、出力に残らない状態が原因でテンプレート全体が解析エラーになる。
- 修正案: `p:ext` ごと除き（空になった `p:extLst` も除く）、section を参照する zoom は解析エラーにする。`show` を消すときは `HiddenSlides` を合わせる。
  section list と `sldRg` は、render の最初（コピーの前）に除くか、解析エラーとして明記する。

### m5（Minor）: §6 の FieldType のコメントと「Type inference」段落が、§2.2 と矛盾したまま残っている
- 根拠: `Bool // … with no tag inside`、`TextList // … no named tag`、「One name used in two ways **on a slide** … is an analysis error」、
  「`{{^x}}` takes the type of `{{#x}}` when both exist」は revision 1 の文言のまま残っている。
  §2.2 は、タグを含む Bool（表の 2 行目と 7 行目）を許し、衝突も scope ごとに判定する（規則 5）。
  `{{#a}}{{x}}{{/a}}` と `{{#b}}{{#x}}…{{/x}}{{/b}}` は、§2.2 では許され、§6 ではエラーになる。
- 修正案: §6 の文言を「型は §2.2 による」に置き換える。

### m6（Minor）: `Template::render(&self, pptx, data)` が、解析したものと別の bytes を受け付ける
- 根拠: 描画は「解析時の段落番号とバイト範囲」で行う（§4）が、渡された `pptx` が解析したものと同じかを確かめない。
  別のファイルを渡すと、関係の無い範囲を書き換えて `Ok` になるか、範囲外で panic する。Python バインディングなど、Rust の公開 API を直接使う呼び出し側が誤用しうる。
- 修正案: `Template` が入力の bytes（または hash）を持ち、一致しなければ `Err` にする。あるいは `render(&self, data)` にする。

### m7（Minor）: 受け入れ条件に局所性の試験が無い
- 根拠: AGENTS.md は、編集が触ったノードの span の外を変えないこと（ADR-0001 T1/T1b/T2）を求めている。しかし、T1 の `duplicate_paragraph` にも、T3 の render
  （layout・master・media・テンプレート以外の part が byte 同一であること）にも、局所性の試験が挙げられていない。
- 修正案: T1 と T3 の Scope に局所性の試験を加える。

### m8（Minor）: 日本語のフィールド名は、一部の structured-output のスキーマ検証を通らない可能性がある
- 根拠: §6 は「structured-output modes」に配慮して `anyOf`/`enum` を選んでいる。一方、Anthropic のツール `input_schema` は、property の key を
  `^[a-zA-Z0-9_.-]{1,64}$` に限るというエラーが報告されている（未確認）。`{{見出し}}` をそのまま key にすると、その経路では使えない。
  この artifact の流れはプロンプトと validate なので、致命的ではない。
- 修正案: T4 のゲートで確かめ、制約があれば、スキーマに ASCII の別名を付ける option を加えるか、制限として記す。

### n1（nit）: 値の `\v`（U+000B）の扱いを明記する
- 根拠: `text::paragraph_segments` は `\v` を改行として通す（`text.rs` 31 行）。`\v` は XML 1.0 の文字ではないので §4 の規則では拒否されるが、
  single-line の `pattern` は `\v` を許す。実装が既存の helper を流用すると、single-line のフィールドで `a:br` を作る。
- 修正案: validate が `\v` を拒否することを §4 に明記し、試験を 1 つ加える。

### n2（nit）: `{{x}}` と `{{^x}}（未入力）{{/x}}` の組み合わせ（docxtemplater でよく使う「空なら代わりの文字」）は、規則 5 でエラーになる
- 根拠: 安全側の拒否だが、テンプレートの作者がまず試す形の 1 つである。
- 修正案: v1 の制限として、§2.2 の表に 1 行加える。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 8 / nit 2）
