# PR #217 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1-attr-order @ feca2c698108fc8f553817d219adf2612f8dc8b2

## 結論（先に）
round 1 の M1（session 内の重複 xf）、M2（row/col の属性順）、n1 は、指摘した操作列では直った。
ただし同じ種類の履歴依存が 2 か所に残る。session の xf が **Base の xf と** 同じ書式になる場合はまとめない（M1）。
Excel が書く `x14ac:dyDescent` 付きの行は並べ替えの対象外になる（M2）。
加えて、n1 の修正で `expect` にした経路は、パーサが受け付ける入力で panic する（M3）。**converged: no**。

## 前ラウンドの解消状況
- M1: 解消（session 内）。round 1 の H9/I9 の 2 履歴と、間に別の xf（bold）を挟んで 3 セルの順を入れ替えた履歴は、
  styles と sheet1 がバイト単位で同一。`compact_styles` の後に `Styles::activate` で作り直すので、
  2 回目の session（保存後に続けて書く場合と、出力を開き直して書く場合）でも sheet1 が同一。
  マージは予約 xf 0 の固定の後に `order` の先頭から代表を選ぶので、xf 0 は常に代表で、末尾追加と正規番号は保たれる。
  `StyleRef`（cell・row/@s・col/@style）はすべて `new_xf` を通るので、まとめた旧 id も書き換わる。
- M2: 一部解消。Base 行・新規行・列（範囲の分割を含む）で、Hidden/Outline/Height/Width の順を入れ替えても同一。
  `x14ac:dyDescent` のある行は未解消（下の M2）。
- n1: 対応済み（`expect` に変更）。ただし「到達しない」という前提が成り立たない（下の M3）。

## Findings
### M1（Major）: session の xf が Base の xf と同じ書式になったとき、まとめずに重複 xf を残す。出力が履歴に依存する
- 根拠（プローブ、Journal の 2 履歴）: Base は、A1 に `NumFormat("0.00")` → `Fill(red)` を当てて Journal で保存した出力
  （`cellXfs` の xf 4 が `numFmtId="2" … fillId="2" … applyNumberFormat="1" applyFill="1"`。前回 session の出力を開き直す、よくある状況）。
  - 履歴 A: `B5: NumFormat, Fill` → 描画バイトが xf 4 と一致して再利用する。`B5 s="4"`、`cellXfs count="5"`
  - 履歴 B: `B5: Fill, NumFormat` → 新しい xf ができ、正規順にするとバイトは xf 4 と同一。`B5 s="5"`、`count="6"`

  最終状態は同じでバイトが違う。今回の merge は `order`（session の生存 xf）の中でしか代表を探さないので、Base の xf とはまとめない。
- 修正案: merge で、生存 session xf が `same_xf` で Base の xf（`items[..base.cell_xfs]`）と一致するなら、その Base の番号へ写す
  （Base のバイトは変わらない）。Base 側に同じ書式が複数あるときは最小の番号にする。上の 2 履歴のテストを付ける。

### M2（Major）: 名前空間付き属性を持つ行（Excel が書く `x14ac:dyDescent`）は並べ替えず、行の属性順が操作順に依存したまま
- 根拠: Base の `<row r="4" ht="15" x14ac:dyDescent="0.25">` に `Hidden(true), Outline(1)` とその逆順を当てると、
  `… x14ac:dyDescent="0.25" hidden="1" outlineLevel="1">` と `… outlineLevel="1" hidden="1">` になる。
  `schema_order_plan` は対象外の属性を見ると `None` を返すため。ADR note はこれを除外と書いているが、
  セルと違って行では Excel 2010 以降の既定の出力で、リポジトリ内の xlsx 58 個のうち 12 個の行がこの属性を持つ。
  round 1 の M2 は実ファイルの多くで直っていない。
- 修正案: 既知の属性だけを remove して schema 順で set し直す（未知の属性は Base 由来で session は触らないので、
  「未知の属性を元の順で先に、既知の属性を schema 順で後に」という形は履歴に依存しない）。
  `schema_order_plan` は未知の属性を `None` にせずに読み飛ばす。セルと xf にも同じ形を使える。行のテストに `x14ac:dyDescent` を入れる。

### M3（Major）: `order_cell_attrs` の `expect` は到達する。Base の属性値が XML の Char でない文字参照なら、保存が panic する
- 根拠: Base のセル `<c s="0" r="A1" ph="&#1;"><v>1</v></c>`（パーサは受け付ける）に `Number(5)` を当てて `save` すると、
  `canonical.rs:119` の `expect("re-setting the node's own attributes")` で panic する。
  `apply_attr_order` は remove の後の `set_attr` で `check_xml_chars` に引っかかる（`InvalidXmlChar`）。
  行の経路（`canonicalize_rows_cols`）は `?` で `Err` を返すが、属性を消した後なので Journal は replay で戻り、
  `<row spans="&#1;" r="1">` に `Hidden(true)` を当てると、何回 `save` しても `Err(Internal { InvalidXmlChar })` になる（保存できない）。
  入力は厳密には非整形式だが、ライブラリが開ける入力で panic するのは避けたい。
- 修正案: `schema_order_plan` が値に `check_xml_chars` をかけ、通らなければ `None`（並べ替えない）。
  これで `apply_attr_order` は失敗しない。セルの panic と、行の保存不能のテストを付ける。

### m1（Minor）: Base の行の、session が触っていない属性まで並べ替える。ADR-0014 の行の allowed diff の外
- 根拠: 自己終了の Base 行 `<row customHeight="1" ht="30" r="3"/>` に B3 を書くと `<row r="3" ht="30" customHeight="1">` になる
  （自己終了でない行 `<row ht="20" r="1" customHeight="1">` は、セルを足しても並べ替えない。扱いがそろっていない）。
  Base の属性順は履歴に依らないので、この並べ替えは oracle 11 には要らない。p4 の `Kind::Cells` は行の開始タグを残差として比べるので、
  属性順が schema と違う Base 行では oracle 4 の判定に引っかかる（`r`・`spans`・`s` の相対順が変わる場合は `EditAttrs` でも同じ）。
  Excel や LibreOffice は schema 順で書くので、実害は小さい。
- 修正案: M2 の形（未知・Base 属性はそのまま、session が足した属性だけ schema 順）にするか、ADR note に「Base 行の属性も並べ替える」と書く。

## 確認したこと（問題なし）
- 予約 xf 0 の固定（`base.cell_xfs == 0`）の後に merge するので、xf 0 は常に代表で、末尾追加と正規番号が保たれる。
- `same_xf` は属性を順不同で比べ、子は `structurally_eq` で比べる。`alignment`/`protection` は `Alignment::attrs()` から
  一括で作り直されるので子の属性順の自由度はなく、過小なマージは起きない。属性数も比べるので過大なマージもない。
- `canonicalize_rows_cols` は `Parsed { dirty: true }` の sheet part だけを見て、`own_dirty` の row/col だけを並べ替える。
  触っていない Base 行（`base_row_attribute_order_is_untouched`）と、セルだけ足した自己終了でない Base 行は元のバイトのまま。
- 2 履歴プローブ（styles と sheet1 がバイト同一）: 新規行で「セル→Hidden→Height」と「Height→Hidden→セル」、
  Base 列の Hidden/Outline の順、範囲 Width と単列 Hidden の順（col の分割）。

## oracle 11（PR #216 と合わせて）
この PR（feca2c69）に PR #216（impl/xlsx-ej-j1e @ 842f630d）を merge したクローンで、
`OOXML_J1_CASES=2000 cargo test --release -p ooxml-xlsx --all-features --lib journal::tests::history`: 9 passed / 0 failed / 4 ignored（衝突なし）。
生成器は Base の xf と同じ書式を別の順で作る履歴や、`x14ac:dyDescent` 付きの行、Char でない文字参照を作らないので、
上の M1〜M3 は oracle 11 では出ない。修正時は固定ケースとして足すこと。

## 判定
converged: no（Blocker 0 / Major 3 / Minor 1 / nit 0）
