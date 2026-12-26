# PR #694 レビュー（Opus, round 1）

対象: impl/pptx-add-table @ f9fa1b503da94c884dd991351f24e4ad2c761f4f

## 結論（先に）
converged: yes。生成する `p:graphicFrame` / `a:tbl` はスキーマ順（nvGraphicFramePr → xfrm → graphic/graphicData@uri → tblPr → tblGrid → tr/tc/txBody(bodyPr, lstStyle, p)/tcPr）で、
python-pptx 1.x の新規表と同じ形。python-pptx で読め（行数・列数・幅・高さ・セル書き込み）、作成直後の表に
`insert_row`/`insert_column`/`delete_row`/`delete_column` を重ねても `check` と再読込が通る。拒否は検証がすべて staging 前で byte-identical。
Blocker/Major は無し。Minor は上限 1000 の根拠の誤記と、上限近くの作成時間。
ただし main と `crates/ooxml-schema/src/generated/pml.rs` で衝突していて CI が走っていない（checks なし）。マージ前に main の取り込み（生成物は再生成）と CI 全緑が要る。

## 前ラウンドの解消状況
round 1 なので無し。

## 確かめたこと（プローブ、コミットしない）
- 構造: `Presentation::new()` + Blank に 2×3、4,000,000×3,000,000 EMU → `gridCol` 1333333/1333333/1333334、`tr h` 1500000×2。要素順はスキーマ（dml-main.xsd CT_Table / CT_TableCell、pml CT_GraphicalObjectFrame）どおり。
- 名前空間: `p:spTree` に `xmlns:a="urn:foreign"` を置いたスライドでも、`p:graphicFrame` に `xmlns:a1=…drawingml/2006/main` を宣言して `a1:` で書く（`insert_with_ns` の衝突回避が効く）。
- a16:rowId/colId: 作らない。PowerPoint・python-pptx とも必須ではなく、id の無い表への `insert_row` は ADR-0013 §2 の id-bearing 経路に入らないので問題なし。作成直後の表への行列の挿入・削除は `check` 通過、再読込で 2×3、`xfrm cx` も列幅の合計に追従。
- 巨大な rect: `x=y=cx=cy=27,273,042,316,900`、7×1000 で Ok。演算は i64 の `/` と `%` だけで、掛け算が無いのでオーバーフローしない（rect の上限は共有の `validate_rect`）。
- python-pptx（スクラッチの venv）: 上の出力を開き、`has_table`、2 行 3 列、幅・高さ、`cell(0,0).text = "x"` が通る。
- z-order / AC: `add_text_box` と同じ後続検査。`trailing_alternate_content_with_a_shape_refuses_and_stays_identical` が拒否と byte-identical を見ている。
- 局所性: slide 以外の zip エントリが raw bytes で同一（`added_table_keeps_other_parts_byte_identical`）。
- `tools/heavy.sh cargo test -p ooxml-pptx --all-features --release`: 全 suite 0 failed。
- 他の open PR: #691（add_shape）と #692（slide settings）も `generated/pml.rs`・`codegen/report.txt`・`write.rs` に触る。`table_add.rs` が使う `text_box::{direct_child, has_shape}` は #691 でも残るので意味的な衝突は無く、後に入る側が生成物を再生成すればよい。

## Findings
### m1（Minor）: 上限 1000 の根拠「スキーマの上限」が誤り
- 根拠: `reference/ecma-376-transitional-xsd/dml-main.xsd:2405`（`gridCol` maxOccurs="unbounded"）と `:2449`（`tr` maxOccurs="unbounded"）。`crates/ooxml-pptx/src/write/table_add.rs:21-23` の doc コメント、ADR-0013 の post-acceptance note（「the schema's own maxima (`a:tr` and `a:gridCol` cap at 1000 each)」）、PR 本文が同じ誤り。値 1000 自体は Issue #682 の仕様（ADR に無ければ 1000）どおり。
- 修正案: 根拠を「ADR-0013 に上限が無いので Issue #682 の既定 1000」に直す（コード・ADR note の両方）。

### m2（Minor）: 上限近くの作成が超線形に遅い
- 根拠: release ビルドで n×n の `add_table` が 50: 16 ms、100: 66 ms、200: 342 ms、400: 1.97 s（負荷平均 7.8–8.9 / 32 コア）。セルごとの `insert` がおよそ O(セル数^1.25) で、1000×1000（受け付ける）は数十秒になる見込み。誤りではない。
- 修正案: follow-up で、行を 1 本組んで複製するなどの一括構築にするか、doc に「大きな表は遅い」と書く。

### n1（nit）: 作成直後の表への構造編集のテストが無い
- 根拠: `tests/add_table.rs` は `merge`/`set_column_width` などは見るが、`insert_row`/`insert_column`/`delete_*` は見ていない（プローブでは通った）。挿入される行・列のセルは `a:lstStyle`・`a:tcPr` を持たない形になる（既存 `TableMut` の挙動、スキーマ上は任意）。
- 修正案: 作成直後の表に行・列を 1 本ずつ挿入して `check` と再読込のサイズを見るテストを 1 つ足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）。マージには main の取り込み（`generated/pml.rs` は再生成）と CI 全緑が先に要る。
