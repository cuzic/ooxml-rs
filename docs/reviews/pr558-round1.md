# PR #558 レビュー（Opus, round 1）

対象: impl/pptx-template-t2a @ 2ba16148a6d7e80f49eee37adbe4a3d5b969218a

## 結論（先に）
`Template::analyze` は ADR-0028 §1〜§3、§4 の解析部分、§5 末段、§6 手順 2 の解析側を満たしている。
§2.2 の解決は外側優先で、#558 の回答どおり同名・同スコープの `#` 出現をまとめている。
ランダム生成した 500 件のテンプレートでテキストボックスの順序を入れ替えても、型と問題コードは一致した。
render 時に初めて拒否されるような検査漏れは見つからなかった（コピー検査、para_shape、bldP/pRg、スライド間リンク、custom show、Zoom、コピー内のハイパーリンク）。
Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしない）
- **順序非依存**: 名前 6 個、深さ 3 までの `#`/`^`/値/`{{.}}` をランダムに組み、3 ボックス × 3 通りの並びで 500 件を解析した。
  スキーマも問題コードの多重集合も全件一致し、「could not be resolved」（不動点が収束しない）は 0 件だった。
  手で作った例も同じ結果だった: `{{#p}}{{#q}}{{r}}…` と `{{#q}}{{#p}}{{r}}…` は両方向で ShadowedName が 2 件。
  `^b` と `#b` を混ぜた形は `a:ObjectList{b:Bool,x:Text}`。
- **ヒント**: `(objects)` と `{{.}}` は ConflictingHint、`(list)` とプロパティも ConflictingHint、`(bool)` の値タグは ConflictingHint。
  `a (bool)` を付けると `{{#a}}{{#b}}{{.}}…` は `a:Bool,b:TextList` になり、`a.b (bool)` はネストしたパスに効く。
  `b (bool)` がネスト先にしか無い場合は UnresolvedDirective。いずれも §2.2 の 4 と §3 のとおり。
- **コピー内容**: 段落セクションでも inline セクションでも、`a:hlinkClick r:id` を持つ run は SectionCopy になった（FormatNotCopyable）。
  コピーされるだけでタグの無い段落の未知の子要素（`a:unexpected`）も SectionCopy になった。
- **AC**: グループ内の `mc:AlternateContent` のシェイプのタグは LockedText になり、フィールドにならない。
  グループ内の普通のシェイプのタグは、正しい shape_id でフィールドになる。
- **directive**: `title：　全角`、`flag （bool） ： f`、`pts.head(text): h`、`layout:x` を受け付けた。
  `layout: a b` と `description(bool): d` はエラーになった。
  `description:`（値が空）、`titlex: y`、`flag(bool)extra: q` は DirectiveLike の warning になった。
- **字句**: `{{{x}}}` は InvalidTag、`{x}}` は UnopenedTag、`{{x　}}`（全角空白）は TagWhitespace、`｛｛x｝｝` は通常のテキスト。
  余分な `{{/a}}` は UnopenedSection。
- **変異**: 「最も内側」解決（`chain.iter().rev()`）では 7 テストが落ちる。全角コロンを外すと `notes_directives_and_fields_share_the_slide` が落ちる。
  残りの 2 つ（シャドーイング検査を消す、LinkSplitByBreak を無視する）は、PR 本文どおり対応するテストが固定していることをコードで確認した。
- `replace.rs` のリファクタ（`break_format` の切り出し）は挙動を変えない。`cargo test -p ooxml-pptx --all-features` は全部緑だった。

## Findings
### m1（Minor）: 同じキーの directive が重なると黙って後勝ちになり、前のものは検査されない
- 根拠: `notes.rs` の `definitions.fields.insert` と `definitions.description = …`。
  `{{#a}}{{x}}{{/a}}` に `x: d1` と `x: d2` を書くと、UnresolvedDirective が段落 1 にしか出ない（段落 0 も同じく未解決）。
  2 つの `description:` は、前の文が消える。両方とも directive として出力から消えるので、作者は気づかない。
  「1 回の解析で全部返す」の趣旨に少し反する。
- 修正案: 定義を段落ごとに保持し、未解決の報告を各段落に出す。重複そのものを error にするかは ADR に無いので Open question にする（`layout` の重複は既に error）。

### m2（Minor）: トップレベルのフィールド名 `description` を directive で記述できない（ADR の文法の曖昧さ）
- 根拠: `key = "layout" / "description" / path` で、`description` はいつもレイアウトの説明として読まれる。
  `{{description}}` というフィールドには説明もヒントも付けられない。`description (bool): …` は「description has no type hint」の InvalidDirective になる。
  `layout` はトップレベルで予約されているが、`description` は予約されていない。
- 修正案: owner に確認する: `description` をトップレベルで予約するか（ReservedName）、ヒント付きの形はパスとして読むか。T2b の schema 生成の前に決める。

### m3（Minor）: `p:htmlPubPr/p:sldRg` があるデッキは、全テンプレートスライドが SlideDuplicate/SlideDelete になる（安全側の過剰拒否）
- 根拠: 既存の `check_show_range` は presProps 全体から `p:sldRg` を探す。解析の除去（`remove_slide_references`）は ADR どおり `p:showPr/p:sldRg` だけを消す。
  そのため、HTML 発行範囲（`CT_HtmlPublishProperties` の `sldRg`）を持つデッキでは ShowRangeByPosition が残る。
  render も同じ除去をするので解析と render は一致し、壊れたファイルは出ない。プローブではなくコードの読みから。
- 修正案: follow-up にする。ADR の note で `htmlPubPr` の範囲も除去対象に加えるか、`check_show_range` の対象を `showPr` に絞る。

### n1（nit）: `Body` に notes の印が無い
- 根拠: `Body` が持つのは `path`、`tags`、`directives` だけ。notes かどうかは `tags[*].occurrence.notes` か、`directives` が空でないことから推すしかない。
- 修正案: T3 で必要になったら `notes: bool` を足す。

### n2（nit）: フィールドの並びが名前順で、テンプレート内の出現順ではない
- 根拠: `scope.rs` は `BTreeMap` で並べる（`points:…,見出し:Text`）。ADR は順序を決めていない。
  T2b の JSON Schema の `properties` の順序は、モデルが値を書く順序に影響する。
- 修正案: T2b で順序の方針（出現順か名前順か）を決め、ADR の note に書く。

## CI
レビュー時点で、Rust 1.99 の test/clippy/codegen ジョブは pending、ほかは全部 pass。マージ前に Rust ジョブの緑を確認すること。
`template/`、`replace.rs`、`write.rs`、ADR-0028 に触る open PR は他に無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）
