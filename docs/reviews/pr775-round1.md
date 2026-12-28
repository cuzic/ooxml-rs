# PR #775 レビュー（Opus, round 1）

対象: loop-dg3a @ 679f3d8ff8acaa4ed617cef000c51d1d4e392e14

## 結論（先に）
スキーマ順（tblPr → tblGrid → tr、tblPr の tblW/jc/tblInd/tblLayout、tcPr の tcW/gridSpan/vMerge/vAlign）、
gridCol 数と各行の Σspan の一致、vMerge の検査（グリッド列と span で照合）、Err ⇒ byte-identical、深さ検査の境界、
返す `ParaRef`（テキストボックスを含む段落の後ろでも正しい）はプローブで確かめて問題なかった。
ただ、`Place::After(セルの最後の段落)` で、最後の要素が `w:tbl` の `w:tc` を `Ok` で書く（Word は壊れたファイルとして扱う）。
converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: セルの最後の段落の後ろに表を入れると、`w:tc` の最後が `w:tbl` になる
- 根拠: 本文 `<w:tbl>…<w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>` に対して
  `insert_table(Place::After(ParaRef::new(MAIN, 0)), &1×1)` が `Ok` を返し、出力は
  `<w:tc><w:p/><w:tbl>…</w:tbl></w:tc>` になる（プローブで確認）。Word はセルの最後の要素が段落であることを求め、
  そうでないファイルは開くときに「読み取れない内容」として扱う（python-docx の `_Cell.add_table` も、
  この理由で表の後ろに空の段落を足している）。受け入れ条件の入れ子の表のテストは `Place::Before` だけなので、この経路は通っていない。
- 修正案: 置き場所の容器がセル（`w:tc`）で、アンカーがその最後の段落なら `Place::After` を、変更前に
  `UnsupportedContext { ancestor: "w:tc" }` で拒否する（`SectionBreakAtEnd` と同じく「先に段落を足す」形）。
  byte-identical のテストを付け、ADR-0011 の note と doc コメントに書く。ヘッダー・フッター・脚注・コメントで最後が表になる形も
  Word で確認していないので、本文以外の容器では同じ拒否にするのが安全（本文は `w:sectPr` があり、Word も受け付ける）。

### m1（Minor）: vMerge 検査の 2 つの変異がテストで落ちない
- 根拠: 手書きの変異を `tables.rs` の `TableSpec::validate` に入れ、`cargo test -p ooxml-docx --test tables create_table` を回した。
  (a) キーをグリッド列 `col` から物理セル番号に変える → 5 件すべて通る（codex の P2 と同じ）。
  (b) `above = current;` を `above.extend(current);` にして、前の行より上の結合も続きとして受け付ける → 5 件すべて通る。
  挙動は今のコードで正しい。
- 修正案: (a) `[span 2, Restart]` / `[1, 1, Continue]` のように物理番号とグリッド列がずれる受理と拒否のケース、
  (b) Restart → 結合なしの行 → Continue の拒否ケースを `create_table_refusals_are_atomic` に足す。

### m2（Minor）: T2 のテストが本文の前後の文字列比較だけ
- 根拠: `create_table_local_and_editable` は `body_of` の `starts_with` / `ends_with` を見るだけで、
  タスク仕様の「`tests/common` の `diff_range` などで、挿入点の外の span が変わらない」テストになっていない（part 全体の比較が無い）。
- 修正案: `word/document.xml` 全体を `diff_range` で比べ、変わった範囲が挿入点だけであることを確かめる。

### n1（nit）: 属性の無いセルにも空の `<w:tcPr/>` を書く
- 根拠: 既定の `CellSpec` で `<w:tc><w:tcPr/><w:p/></w:tc>`。スキーマ上は正しいが、`w:trPr` は「無ければ書かない」にしているのと揃っていない。
- 修正案: tcW・gridSpan・vMerge・vAlign のどれも無ければ `w:tcPr` を書かない（深さ検査の `has_property` とも合う）。

## 確かめて問題なかったこと
- 要素の順序: `<w:tbl><w:tblPr>(tblW, jc, tblInd, tblLayout)</w:tblPr><w:tblGrid>…</w:tblGrid><w:tr>…`。trPr は choice なので順序自由。
- 検査はすべて書き込み前。拒否 9 種と NamespaceNotInScope / TooDeep が `refused` で byte-identical を確かめている。
- 深さ: 入れ子 78〜83 段で挿入と再読み込みが通り、84 段で TooDeep（再読み込みできないものを `Ok` で書かない）。
- `w:txbxContent` を含む段落の `Place::After` でも、返す `cells` は `cell_ref` と一致する。
- `Place::After(本文の最後の段落)` で `w:sectPr` の無い本文は表で終わる（Word は受け付ける）。A2 の形は `SectionBreakAtEnd`。
- 他の open PR と触るファイルの重なりなし。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
