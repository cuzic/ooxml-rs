# PR #793 レビュー（Opus, round 1）

対象: loop-dg1 @ f162e5bd8b9adf34df8194376d7de54d7a02cc7c

## 結論（先に）
4 つのメソッドは `ooxml_core::doc_props` にそのままつないでおり、part・relationship・content type の作成、
名前空間（cp / dc / dcterms + `xsi:type="dcterms:W3CDTF"`）、app.xml の統計の保持はどれも正しい。
StaleFieldRisk のゲートは、プローブで試した経路（単純フィールド / 複合フィールド、instrText が分かれた
複合フィールド、本文のテキストボックス、大文字小文字、余分な空白、スイッチ、`INFO` / `DOCPROPERTY` の別名、
CREATEDATE などの直接のコード）をすべて拒否し、どの拒否もバイト同一だった。Blocker と Major は無いので
converged: yes。Minor 3 件は follow-up でよい。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 生成される part: `docProps/core.xml` は `cp:coreProperties` の下に、要素ごとに `dc` / `dcterms` / `xsi` を宣言する
  （coreProperties は `xs:all` なので順序は自由）。`_rels/.rels` に core-properties（package 名前空間）と
  extended-properties の関係、`[Content_Types].xml` に 2 つの Override が入る。
- W2 プローブ（すべて `StaleFieldRisk` で拒否、出力はバイト同一）: テキストボックス内の複合フィールド
  `{ doc|property  "Title"  \* MERGEFORMAT }`（instrText 2 つに分割）、`  title  \* Upper `、
  `CREATEDATE \@ "yyyy"`（created）、`INFO   keywords `、`DOCPROPERTY LastPrinted` / `CreateTime` /
  `Category` / `"Content Status"` / `ContentType` / `Version` / `Comments`、`AUTHOR \* Caps`。
  無関係なフィールド（title を書くときの `DOCPROPERTY Company`、`DOCPROPERTY Template`、`SUBJECT`）は `Ok`。
- 手書きの変異: (1) 走査を本文の story だけにする（`stories().take(1)`）、(2) 別名の照合
  （`aliases.contains`）を外す。どちらも `doc_props::tests::property_fields` が落ちる。
- main とは clean merge（`git merge-tree`、GitHub も MERGEABLE）。PR #787 とも clean merge で、触るファイルの重なりは
  `lib.rs` だけ（別の行）。manual_check のファイルは追加していないので lo-check の項目は要らない。
- CI: Rust（test / clippy / codegen --check）、docx の python-docx 読み戻し、libreoffice、Python binding がすべて pass。

## Findings

### m1（Minor）: 空白をすべて消してから比べるので、無関係なプロパティ名でも拒否する
- 根拠: `doc_props.rs:76` の `name.replace(' ', "")`。`DOCPROPERTY "Ti tle"`（カスタムプロパティ）があると
  `set_core_text_property("title", …)` が `StaleFieldRisk { codes: ["DOCPROPERTY TI TLE"] }` になる（プローブ）。
  拒否する側に倒れるだけなので Minor（loop の codex レビューの P2 と同じ）。
- 修正案: Word の名前を空白入りのまま別名表に書き（例: `LAST SAVED BY` が必要ならそれも）、`normalize_name`
  した名前と完全一致で比べる。

### m2（Minor）: 開くときの W2 走査と、このゲートの走査とで対象の part が違う
- 根拠: `Document::from_bytes` は story の関係が指す part をすべて `FieldScan` するが、ルート要素が種類と合わない
  part（header の関係が `w:ftr` ルートの part を指すなど）は story にしない（`document.rs` の
  「scanned (W2) but is not a story」）。`check_property` は `self.stories()` しか見ないので、その part の
  `TITLE` を見落とし、`set_core_text_property("title", …)` が `Ok` になる（プローブ。`TITLE` は SAFE なので
  `write_gate()` も `Ok`）。規格外の入力なので Minor。
- 修正案: 開くときに走査したすべての part のフィールドキー（`refused` に渡す前の `codes`）を保持して使う
  （ただし後からフィールドを足す API があればその分も足す）か、同じ part の集合を走査する。

### m3（Minor）: ゲートのテストが単純フィールド・ヘッダーの経路しか押さえていない
- 根拠: `property_fields` はヘッダーの `w:fldSimple` だけ。複合フィールド（`w:fldChar` + 分割された `w:instrText`）、
  本文・テキストボックス・脚注、大文字小文字・空白・スイッチ付き、`CREATEDATE` などの日付キーの経路はテストが無い
  （挙動は上のプローブで正しい）。
- 修正案: 本文のテキストボックス内の複合フィールド `DOCPROPERTY  "Title" \* MERGEFORMAT` と `CREATEDATE \@ …`
  （created）の 2 ケースを `property_fields` に足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
