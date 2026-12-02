# PR #217 レビュー（Opus, round 4）

対象: impl/xlsx-ej-j1-attr-order @ 16f6623a34b3b4821dad6e5f2a833332092a7fbe

## 結論（先に）
round 3 の M1・m1 は挙動で直っている。属性の集合と値が Base と等しいノードは Base の開始タグの順に戻り、
それ以外は schema 順になる。行・列・セルで確かめた。部分的に等しいノードの順も履歴に依存しない。
残ったのは Minor 2 件。1 件目は、子を持たないセルを作り直す既存の経路が、この規則を通らないこと。
2 件目は、ADR note の「byte-identical」が属性の綴りまでは保証しないこと。**converged: yes**。

## 前ラウンドの解消状況
- M1: 解消。`attr_rule` は、ノードの span にある Base の開始タグを読み、`(prefix:local, 値)` の集合が等しければ
  `AttrRule::Base`（元の位置で安定ソート）を返す。プローブ（no-op の履歴と、往復する履歴を比べる）:
  - 行 `<row customHeight="1" r="1" ht="20" xmlns:x14ac=… x14ac:dyDescent="0.25" spans="1:2">` に Height 30→20: no-op と同一。
  - 行の Hidden false→true と Outline 0→1、`s="0" customFormat` の行に `set_row_style_index(0)`: どれも no-op と同一。
  - 列 `<col width="10" hidden="1" max="3" min="1" customWidth="1"/>` に、全範囲の Hidden 往復と Width 20→10: no-op と同一。
  - セル `<c s="1" r="A1" t="b">` に `Bool(true)`、`Number(3)` の後に `Bool(true)`: どちらも Base のバイト。
    名前空間付きの属性 `q:z="&amp;"` を持つセルも同じ。
  - 部分的に等しい場合: `<row hidden="1" r="1" ht="20" customHeight="1">` に `Outline(1)` を当てた結果と、
    `Hidden(false), Outline(1), Hidden(true)` を当てた結果は同一で、schema 順になる。
  - 変異: `AttrRule::Base` の腕を schema 順に替えると、xlsx の lib テストが 3 件落ちる。
- m1: 解消。ooxml-core のテストで、並び済みのノードは `false` を返し、dirty が立たず、`serialize` が入力と同じであることを確かめている。

## Findings
### m1（Minor）: 子を持たないセルの作り直し（`plan` の `rebuild`）が Base の順の規則を通らない
- 根拠: Base `<c s="1" r="A1"/>` に `Number(3)` の後で `Clear` を当てると、`<c r="A1" s="1"/>` になる
  （no-op の履歴では Base のバイトのまま）。最終的な属性の集合は Base と等しい。`canonicalize_at` は、子が無く
  `COPIED` の属性だけを持つセルを span の無い新しいノードに置き換え、`COPIED` の順で書く。そのため `order_cell_attrs` に届かない。
  この経路は main にもある。Excel は `r s t` の順で書くので、Excel の出力では起きない。ADR note の
  「same attribute set and values → Base order」とは食い違う。
- 修正案: `rebuild` の属性が Base の開始タグと集合で等しく、順だけが違うときは、`rebuild` の代わりに `set_s` と `order_cell_attrs` の経路を通す。
  または note に例外として書く。

### m2（Minor）: 「byte-identical to the Base's」は属性の順についてだけ成り立ち、綴りまでは保証しない
- 根拠: Base `<row r='1' hidden="1" xmlns:q="urn:q" q:z="a&amp;b&#x41;&quot;" spans="1:2">` で Hidden を往復すると、
  属性の順は Base に戻る。ただし core がタグを再描画するので、`r="1"` と `q:z="a&amp;bA&quot;"` になる（既存の挙動）。
  属性の値に生のタブがあると、core は属性値を正規化してスペースに変える。`source_attrs` は正規化しないので
  集合が一致せず、schema 順になる（`spans` が `hidden` の前に移る）。それでも、触った履歴どうしの結果は同じになる。
- 修正案: note を「Base の順で（`'`・文字参照・空白の綴りは core の再描画に従う）」と書き直す。
  `source_attrs` で XML 1.0 の属性値正規化（`\t\r\n` をスペースにする）をしてから比べる。

## 確認したこと（問題なし）
- Base との対応づけは、`r`・行番号・min–max で探すのではなく、ノード自身の span で行う。行の挿入や削除で `r` が変わった行は、
  集合が変わるので schema 順になる。分割された列は、元のノードの `max` が変わるので schema 順になり、
  切り出した列には span が無いので、これも schema 順になる。列の結合はどの op も行わないので、結合された列が Base と対応づく経路は無い。
- 値の比較は、両辺とも unescape した値で行う。`RawAttr::value` と `quick_xml::escape::unescape`。`&amp;`・`&quot;`・`&#x41;` は一致する。
- `Skip`（Base の開始タグが読めない）は、従来どおりノードに触らない。
- CI（head 16f6623a）: pptx T3 read-back（python-pptx 1.0.2）、docx/openpyxl read-back、libreoffice、
  Python binding（ubuntu・windows）、test/clippy/codegen --check（Rust 1.99）は、すべて pass。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
