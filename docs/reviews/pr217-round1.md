# PR #217 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1-attr-order @ 83d243375a1805f882798387702d45d55fb5fb97

## 結論（先に）
変更自体は正しい。使っている順序は ECMA XSD（`reference/ecma-376-transitional-xsd/sml.xsd`）の
`CT_Xf`・`CT_NumFmt`・`CT_Cell` と一致する。並べ替えるのは session の xf と変更セルだけで、Base の xf やセルはバイトが変わらない。
`compact_styles`・`canonicalize_cells` の呼び出し元は `journal/commit.rs` だけなので、逐次経路の出力は変わらない。
ただし、同じ「属性順が履歴で決まる」問題が 2 か所に残る（M1: 同じ書式の xf が重複して残る、M2: row/col）。
現実的な操作列でバイトが変わるので **converged: no**。

## 前ラウンドの解消状況
（round 1 なので該当なし）

## 確認したこと（問題なし）
- 属性順: `XF_ATTRS` は `CT_Xf` の宣言順と、`NUMFMT_ATTRS` は `CT_NumFmt` と、`CELL_ATTR_ORDER` は `CT_Cell`（`r s t cm vm ph`）と一致する。
  `ALIGNMENT_ATTRS` と `PROTECTION_ATTRS` も `CT_CellAlignment`・`CT_CellProtection` と一致する。
- 局所性: 並べ替えるのは `items[base_count..]` の生存エントリと、`subtree_dirty` の変更セルだけ。
  Base の xf やセルが変わらないことは `base_*_attribute_order_is_untouched` で確かめている。R2 で戻されたセルは clean なので触らない。
- 属性の保存: `schema_order_plan` は、未知・名前空間付き・重複の属性があれば `None` を返す（ノードを変えない）。
  値は unescape したものを `set_attr` で書き直すので、二重エスケープは起きない。
- C4b との関係: 予約エントリ（xf 0）を先頭に固定する処理と末尾追加は並べ替えの前に終わる。
  `table_entries` は並べ替えの後に取り直すので、`base_count + pos` は生存エントリを指す。
- docx/pptx と Layer 2 は無変更（差分は ooxml-xlsx と ADR だけ）。
- プローブ（Journal の 2 履歴でバイトを比較。コミットしていない）:
  - `Font(bold)` と `Format{font}` → 同一
  - font→numfmt→fill とその逆順 → 同一
  - 新規セルと Base セルでの文字列や論理値と書式の順序違い、inline 文字列の先頭空白 → 同一（sst `si` は差なし）
  - 新しい行を「セル→行の高さ」と「行の高さ→セル」で作る → 同一
- `cargo test -p ooxml-xlsx --all-features --lib`（j1e / base_* / journal::）: 137 passed。

## Findings
### M1（Major）: xf の再利用キーが描画バイト（属性順を含む）なので、同じ書式に別の順で達した 2 つのセルは別々の xf になる。並べ替えた後は同一バイトの重複 xf として残る
- 根拠: Journal で、H9 と I9 に同じ書式（fill red + `0.00`）を付けた。
  - 履歴 A: `H9: Fill, NumFormat` / `I9: NumFormat, Fill`
  - 履歴 B: 両方とも `Fill, NumFormat`

  最終状態は同じ（2 セルとも同じ見た目）。ところが A の保存結果は `cellXfs count="6"` で、
  `<xf numFmtId="2" fontId="0" fillId="2" borderId="0" xfId="0" applyNumberFormat="1" applyFill="1"/>`
  が 2 つ並び、`I9 s="5"` になる。B は `count="5"` で、`I9 s="4"` になる。
  原因は `Styles::entry` の `t.reuse.get(&key)` で、`key` は `render` の出力なので属性順に左右される。
  一方、新しい並べ替えは保存時に行うだけで、重複エントリはまとめない。
  oracle 11 の noise（1 回のパッチと書き戻し）ではこの状況は作れない。しかし J1e-1 と同じ種類の履歴依存が、セル 2 つで現実的に起きる。
- 修正案: `compact_styles` で、並べ替えた後の描画バイトが同じ生存 xf を 1 つにまとめ、旧 id をすべて同じ新 id へ写す
  （逐次経路は変わらない）。上の 2 セルの履歴で両方の出力が同じバイトになるテストを付ける。

### M2（Major）: row と col の属性順が、行・列プロパティ操作の順に依存する
- 根拠: Journal の保存結果。
  - `row(8, Hidden(true)), row(8, Height(20))` → `<row r="9" hidden="1" ht="20" customHeight="1"/>`
  - 逆順 → `<row r="9" ht="20" customHeight="1" hidden="1"/>`
  - `Outline(1)` と `Height` でも同様（`outlineLevel` の位置が変わる）
  - 列も同様: `cols(5,5,Hidden)`, `Width` → `width="20" hidden="1" customWidth="1"`。逆順 → `width="20" customWidth="1" hidden="1"`

  最終状態は同じでバイトが違う。ADR に追加した note は「session が作った・変えたノードはスキーマ順」と一般化して書いており、
  例外として挙げているのは fonts/fills/borders だけ。row と col は暗黙に漏れている。
  （oracle 11 の noise はセル操作に限られるので、生成器では出ない。）
- 修正案: 次のどちらかを owner/設計者が決める。
  - Row/Cols 操作が触った行・列にも、保存時に `CT_Row` 順（`r spans s customFormat ht hidden customHeight outlineLevel collapsed thickTop thickBot ph`）、
    `CT_Col` 順（`min max width style hidden bestFit customWidth phonetic outlineLevel collapsed`）を当てる。
  - または、ADR の note を「セルと styles の生存エントリに限る。row/col は対象外」と明記して範囲を絞る。

### n1（nit）: `order_cell_attrs` が `apply_attr_order` の `Err` を `let _ =` で捨てている
- 根拠: `canonical.rs` の `order_cell_attrs`。属性をすべて remove した後で set が失敗すると、属性が黙って消える
  （いまは `set_attr` が失敗しえないので到達しない）。
- 修正案: `expect` にするか、計画の段階で書けることを保証する旨のコメントを付ける。

## PR 外の観察（この PR の指摘には数えない）
存在しないセル（例: `B2`）に noise として「Fill パッチ → `StyleIndex(0)` で書き戻し」を入れると、保存結果に `<c r="B2"/>` が残る。
値の noise（`Number` → `ClearValue`）では、列スタイルを継いだ `<c r="B2" s="1"/>` が残る。
R2 は Base に無かったセルを「無い」状態へは戻さない。oracle 11 の生成器が存在しないセルを noise の対象にするなら差になるので、
#216 の生成器の範囲と合わせて確認が要る。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 0 / nit 1）
