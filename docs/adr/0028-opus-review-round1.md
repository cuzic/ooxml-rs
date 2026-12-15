# ADR-0028 レビュー（Opus, round 1）

対象: plan/pptx-template @ b5d3d6e82894d4e206ab60aa0cb6f8e27e2f4b75

## 結論（先に）
スライド単位の組み立て（duplicate → fill → delete）は既存 API で成り立つという spike の結論は妥当だが、
規則のいくつかが docxtemplater の実際の挙動と食い違い、owner の Q5（docxtemplater 互換の部分集合）を満たしていない。
ほかに、値の再展開、ノートの通常の行を黙って消すこと、型推論の未定義ケース、render 時の拒否が事前検査から漏れること、
snapshot を戻す仕組みが存在しないことが、どれも実装前に規則として決める必要がある。converged: no。

## Findings

### M1（Major）: 「部分集合だけを使うテンプレートは docxtemplater でも同じに描画される」という主張が、規則のうち 3 つで成り立たない
- 根拠:
  - タグ内の空白: §1 の文法は `"{{" sp* body sp* "}}"` と `"#" sp* name` で空白を許すが、docxtemplater の既定パーサは
    タグを trim しない（https://docxtemplater.com/docs/configuration/ の parser の節: `{  foo + bar }` の値は `"  foo + bar "`、
    `return scope[tag]`）。`{{ title }}` は docxtemplater では `scope[" title "]` になって undefined になり、§8 の「`nullGetter` が throw する」
    差分テストは失敗する。`{{# x}}` も同じ。
  - paragraphLoop の「タグだけの段落」: §2 は「each tag alone in its own paragraph (spaces aside)」とするが、
    docxtemplater の文書は「If the paragraph contains leading or trailing whitespace」なら paragraphLoop が効かないとしている
    （同ページ paragraphLoop の節）。前後に空白があるタグ段落を、ADR は段落ループとして扱い（タグ段落を消す）、docxtemplater は消さない。
  - 改行: §4 は値の `\n` を `a:br` にするが、docxtemplater の既定（`linebreaks: false`）は「linebreaks will be ignored,
    all characters will be written on the same line」。§8 の設定（`delimiters` と `paragraphLoop` だけ）では `\n` を含む値で結果が食い違う。
  - あわせて、§2 の「`a:p` が無くなるなら空段落を 1 つ残す」は docxtemplater には無い挙動で、O4 の「差が出たら ours changes to match」と衝突する
    （合わせると `a:p` の無い `txBody` を書くことになる）。
- 修正案: 空白を許さない（`{{` と `}}` の直後直前、`#`/`^`/`/` の後）か、空白を「解析エラー」にする。タグ段落の条件は「段落のテキストがタグと完全一致」にする。
  互換の設定に `linebreaks: true` を加える。空段落を残す規則は O4 の「意図した差分」（strict と同列）として列挙し、差分テストで除外する。

### M2（Major）: 値の中の `{{…}}` が再展開されうる（単一パスで描画するという規則が無い）
- 根拠: §4 は「Exactly the ADR-0008 §4 rules」とだけ書き、置換の順序と範囲を定めていない。spike（`spike_lib.rs` の render）は
  フィールドごとに `replace_all(pattern, …, Scope::Slide(at))` を順に呼ぶ。この実装では、`title` の値が `"{{subtitle}}"`（モデルの出力なので
  起こりうる）なら、後の `subtitle` の置換で書き換わる。`"{{/points}}"` を含む値は、section 構造の再走査を壊す。docxtemplater は値を再解析しない。
  ノートでは、値の行が `layout: x` の形なら、directive の除去を埋めた後に行うと黙って消える（順序も未定）。
  どれも `Ok` のまま結果が誤る。
- 修正案: 「タグは解析時の位置（段落・run の範囲）で 1 回だけ置換し、挿入した値は再走査しない。directive の除去は値を埋める前に、解析時の段落番号で行う」と規則にし、
  値に `{{x}}`・`{{/x}}`・`layout: x` を含むテストを T3 の受け入れ条件に入れる。

### M3（Major）: ノートの「directive」の定義が広すぎて、通常のノートの行を出力から黙って消す
- 根拠: §3 の `key = "layout" / "description" / path`、`path = name *("." name)` で、`name` は空白と `{ } # ^ / . :` 以外の任意の文字なので、
  `URL: https://example.com`（key `URL`）、`https://example.com` だけの行（key `https`、値 `//example.com`）、`10:00 開始`（key `10`）、
  `Q: …` / `A: …`、`注意：ここを強調`（全角コロン）が、すべて directive になる。「A path naming no field is a warning」だが、
  directive なので出力の各コピーのノートから消える。発表者がテンプレートのノートに書いた台本が、警告 1 行で黙って失われる。
  また `要点：{{summary}}` のように値にタグを含む行は directive でありながらフィールドでもあり、扱いが決まっていない。
- 修正案: directive は `layout`・`description` と、**このスライドのフィールドに解決する** path だけにする（解決しない `x: …` は通常のテキストとして残す）。
  directive の値にタグがあれば解析エラーにする。

### M4（Major）: 型推論に未定義のケースがあり、JSON Schema が決まらない
- 根拠: §2「a name inside a section is a property of the item unless the same name is used outside every section」と §6 の表の組み合わせで:
  - `{{^x}}{{msg}}{{/x}}` だけ（`{{#x}}` 無し）: x は `Bool` だが、規則では `msg` は x の item の property になる。Bool に item は無い。
  - `{{#vip}}（重要）{{title}}{{/vip}}` で `title` を外でも使う: 中のタグは全部外側のフィールドなので、「no tag inside」（Bool）にも
    「holding named tags」（ObjectList の property）にも当たらない（property 0 個の ObjectList か Bool か不明）。
  - 外で使わない名前を含む条件 `{{#has_date}}日付: {{date}}{{/has_date}}` は `ObjectList([date])` になり、条件として書いたつもりが
    `[{"date": …}]` を要求する。§2 の表の `true` 行がこの形では使えないことが ADR に書かれていない。
  - 入れ子の同名 `{{#a}}…{{#a}}…{{/a}}…{{/a}}`、外側と内側の section に同じ名前 `{{#a}}{{x}}{{#b}}{{x}}{{/b}}{{/a}}`
    （x は a の property か b の property か両方か）、`{{#x}}{{x}}{{/x}}`。
  - 同じ section 名を 1 枚のスライドで 2 回使い、中身の名前が違う（`{{#a}}{{x}}{{/a}}` と `{{#a}}{{y}}{{/a}}`）: property を合併するのか、エラーか。
  - ノートとスライドが「one scope per slide」を共有する場合に、上の判定が両方をまとめて見るのか。
- 修正案: 名前の解決を「最も内側の section の item に属する。ただしその名前が外側の scope（外側の section か slide 直下）でも使われていれば外側」と再帰的に定義し、
  inverted section の中は外側の scope とする。上の各ケースの結果（型かエラーか）を表にし、T2 の受け入れ条件にする。

### M5（Major）: render 時の拒否が `analyze`/`validate` の検査から漏れ、「step 2 の Err はバグ」（§6 step 3）が成り立たない
- 根拠:
  - データ依存の拒否: 値に `\n` があると replace の規則 5 で `a:rPr` を subtree copy する（`crates/ooxml-pptx/src/replace.rs` 1–27 行と 402–420 行）。
    開始 run に `a:hlinkClick` があり、タグが run の途中で終わる場合は `LinkSplitByBreak`、`a:rPr` に `extLst` や MC などがあれば
    `FormatNotCopyable`（ADR-0005 §6 の表）になる。§6 step 1 の validate はこれを見ない。どちらもモデルの答え次第で起き、`validateData`（JS）では検出できない。
  - 削除側の拒否: `Layout` には `duplicable` しか無く、`check_delete` の結果を持つ場所が無い。`delete_slide`（`slides.rs` 551–620 行）は、custom show、
    ほかの part からの関係、Slide Zoom の `sldId` 参照で拒否する。さらに `duplicate_slide` は `REL_SLIDE`（スライドへのジャンプのリンク）を
    `DUPLICATE_TYPES` としてコピーする（`slides.rs` 59–71 行）。テンプレートスライドが自分自身や別のテンプレートスライドにリンクしていると、
    コピーがテンプレートを参照し続けるので、テンプレートの削除が `SlideIsReferenced` で必ず失敗する。元の package に対する `check_delete` では、
    コピーが作るこの参照は見えない。
  - 段落・run のコピーの拒否: §5 は `duplicate_paragraph` の拒否を `a:fld` と既存のガードだけとしているが、コピーするとき、ADR-0005 §9 の
    copy primitive の制約（`FormatNotCopyable`、`Core(TooDeep)`、`mc:AlternateContent`）がどう適用されるかが書かれていない。
    inline section の run コピーも同じ。`mc:AlternateContent` の中のシェイプにあるタグ（`InsideAlternateContent`）も、§1 の解析エラーの列挙に無い。
- 修正案: `analyze` は、各テンプレートスライドについて `check_duplicate` と「全テンプレートスライドを消す」前提の削除検査（コピー由来の参照を含む）を実行し、
  各タグについて、改行を含む値を入れられるか（`a:br` が可能か）と、section 内のコピーが可能かを `Occurrence` に記録する。改行できないフィールドは、
  validate で `\n` を拒否するか、schema の description に書く。テンプレート間のスライドジャンプのリンクは、「コピー先に付け替える」か「解析エラー」のどちらかに決めて書く。

### M6（Major）: 「Snapshot the package」を実装する手段が無く、render の `Err ⇒ byte-identical` を確かめる試験も無い
- 根拠: `Presentation`（`presentation.rs` 61 行）と `ooxml_core::Package`（`package.rs` 177 行）はどちらも `Clone` ではなく、snapshot や rollback の API も無い
  （`grep snapshot|rollback|restore` は 0 件）。§5 の T1 の追加にも含まれていない。`to_bytes` → `from_bytes` で戻すと、
  セッション状態（`slide_id_high_water`、`comment_ids`、`tables`）が失われる。その結果、失敗した render の後の `add_slide`/`duplicate_slide` が、
  削除済みの `sldId` を再利用しうる（ADR-0012 §3 の high-water 規則に反する）。また step 2 の失敗は「バグ」と定義されているので、自然な入力では起こせない。
  T3 の「snapshot restore」に障害注入の方法が無く、AGENTS.md の「拒否は無変更」のテストが書けない。
- 修正案: render の入出力を bytes → bytes にして、内部で専用の `Presentation` を開き、成功したときだけ結果を返す形にする（呼び出し側の状態に触れない）。
  あるいは `Presentation` に `Clone` を追加することを T1 に入れる。そのうえで、`#[cfg(test)]` の失敗注入点（n 枚目の複製後に Err）で byte 同一を確かめるテストを T3 の受け入れ条件にする。

### m1（Minor）: inline section が `a:fld` を含む場合の規則が無い
- 根拠: §2 は、paragraph section に `a:fld` があれば `@id` が重複するとしてエラーにする。inline section の run コピーで同じ `a:fld` を複製する場合については書いていない。
- 修正案: inline section でも同じくエラーにする（または両方とも許す根拠を書く）。

### m2（Minor）: 非表示のテンプレートスライドと section の結果が定義されていない
- 根拠: `duplicate_slide` は `show="0"` を保つ（`slides.rs` 783 行の `hidden`）。テンプレートを非表示にしておくと、出力の全スライドが非表示になる。
  コピーは末尾に追加され、`insert_into_sections`（`slides.rs` 963 行以降）で直前のスライド、つまり最後のテンプレートの section に入る。
  そのため、出力は最後の section 1 つにまとまる。空になった section を消す処理は既存 API に無く（`remove_from_sections` は空の section を残す）、§5 と T1 にも無い。
- 修正案: コピーの `show` をどうするか（消すか警告か）と、section の扱いを規則にし、空の section を消す処理を T1 か T3 のスコープに明記する。

### m3（Minor）: `validateData` が Rust の検査を JS で複製していて、規則がずれる危険がある
- 根拠: §7。検査の内容（XML で書けない文字、strict なキー、型、M5 で加わる改行の可否）は Rust 側と二重に実装される。Wasm の呼び出しは 1 回あたり ms 未満で、
  analyse も 28 ms（spike）なので、「Wasm 往復を避ける」という理由は弱い。
- 修正案: `validateData` は Wasm の `validate` を呼ぶようにし、JS 側の実装と比較テストを無くす。

### m4（Minor）: 「Wasm は inline でなければならない」の前提と、Wasm を compile できるかの確認が、artifact の規則と合っていない
- 根拠: artifact の規則は、ファイルから公開したページが自分のファイルを相対パスで読めることを認めている（fetch で禁止されるのは他ホストだけ）。
  一方、CSP が `WebAssembly.instantiate` を許すかは、ADR にも spike にも確認が無い（spike は Node だけで動かしている）。
- 修正案: 小さな wasm を instantiate する artifact で確認し、その結果を「Constraints」に記録する。相対パスで `.wasm` を置く案も比較に入れる。

### m5（Minor）: スライド上の文字どおりの `{{` を書く手段が無い
- 根拠: §1 では、解析できない `{{…}}` はすべて解析エラーになる。コード例などで `{{` をスライドに載せたいテンプレートは使えない。
- 修正案: v1 は制限として明記する（docxtemplater にも escape は無いので、互換の範囲では妥当）。

### n1（nit）: schema の `"layout": { "enum": [...] }` に `"type": "string"` を付ける
- 根拠: structured-output の実装の中には、すべてのスキーマに `type` を要求するものがある。
- 修正案: `{ "type": "string", "enum": [...] }`。

## 判定
converged: no（Blocker 0 / Major 6 / Minor 5 / nit 1）
