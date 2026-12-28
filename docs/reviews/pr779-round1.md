# PR #779 レビュー（Opus, round 1）

対象: impl/opx-gw5 @ 253c8f00

## 結論（先に）
書き込み経路そのものは正しい。`CT_Font` は `xsd:choice maxOccurs="unbounded"` で子の順序に制約がなく、
`<font/>` も妥当。フォント表の再利用キーは描画したバイト列なので、宣言だけのフォントと完全なフォントは、
同じ XML になるとき（同じ意味のとき）しか合わない。`set_font` の挙動も変わらない
（`build_font` は `u8::MAX` で `build_font_with` を呼ぶ。Python の `font_arg` も、必須の欠落は同じ `TypeError`）。
ただし新しい Part A op `CellCall::DeclaredFont` が ADR-0024 oracle 1 に入っていない（M1）。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: 新しい Part A op `CellCall::DeclaredFont` が oracle 1 で生成されない
- 根拠: `journal/tests/oracle1.rs` の `StyleK`（L99）と生成（L1119–1140）に宣言だけのフォントが無い。
  G-W1b（`StyleK::Align`）と G-W6 は、ADR-0039 受け入れ条件 2 とレビュー（0039 round2 m1）で oracle 1 の
  対象とされた。G-W5 も新しい `CellCall` で、Journal の undo/truncate、R1 の判定、セッション内のフォントの再利用
  （宣言だけの `<font><b/></font>` と完全な bold フォントが同じセッションにある場合）を通るが、
  これを順次適用の Workbook と突き合わせるテストが無い。PR のテストは `set_declared_font` を直接呼ぶだけ。
  また skip の集計（L1421–1438）は `CellCall::DeclaredFont` を挙げておらず、生成すれば `_ => skip_content` に数えられる。
- 修正案: `StyleK::DeclaredFont(bool)`（例: `fields == 0` の bold と、`DECLARED_FONT_SIZE` だけの italic）を
  oracle 1 の生成に加え、skip 集計で `CellCall::DeclaredFont(_)` を `skip_style` に入れる。

### n1（nit）: 宣言していない `name`/`size` の値は書かれず、読み戻すと既定値になる
- 根拠: `fields == 0` で `font.size = 14` を渡すと、`cell_styles` は `Font::default()` のサイズを返す
  （`read_font_with` L171）。`fields` は一致するが `DeclaredFont` 全体の等値は一致しない。設計どおりだが、
  `CellMut::set_declared_font` の doc に「宣言していない name/size の値は無視する」と 1 行あるとよい。

（作者の Open questions のうち、別メソッドにすることと、`Font` で表せないフィールドを compat 層 C2 で拒否することは
リードが決定済みのため、ここでは扱わない。）

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 1）
