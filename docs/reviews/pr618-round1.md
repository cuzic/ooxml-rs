# PR #618 レビュー（Opus, round 1）

対象: perf/xlsx-row-op-append @ 9ffa1c572b480bffe2872c1ae8fac5368c0fea09

## 結論（先に）
`renumber` の path 化と、`validate` の走査での式セル収集は、旧経路と同じ木を同じ順に辿り、同じ条件で同じ値を書く。
旧経路と結果が変わる入力は見つからなかった（下の 12 種の入力 × 4 操作を、`VERIFY_RENUMBER` / `VERIFY_FORMULA_PATHS` を on にして走らせた）。
Err の出力はすべてバイト単位で同一。手書き変異 4 つのうち 3 つはテストで落ちた。残った 1 つは等価変異と判断した。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
round 1 のため該当なし。

## 確認したこと

- **走査の同一性**: `GridPlan::validate` も旧 `formula_paths` も、ルートの `indexed_elements()` から最初の `sheetData` を探し、
  その `row` 子と `c` 子を子 index の順に辿る（QName は名前空間で比べるので、prefix の有無は効かない）。
  旧 `formula_paths` の条件（`f` 子があり、`CellIndex::parse(r)` が成功する）に当たるセルは、`validate` が同じ `xml_cell`
  で必ず読んでいる。読めなければ `validate` が `Err` を返すので、収集が途中で終わった一覧が使われることはない。
  `validate` が `Ok` で返る経路に、途中の `break` や `continue` は無い。
- **間に木が変わらないこと**: `validate` から features ループまでの間に、編集するシートの木を書き換える処理は無い。
  `ensure_index`、`load_context`、`plan_formulas(&Workbook)` は読むだけで、names の書き換えは `Change::doc` のコピー
  （workbook part）に対して行われる。
- **`renumber`**: `di` は `sheet_data(doc)?`（旧経路と同じ `into_child_by`）の path から取る。`lens_mut_at` は
  `element_at` で path の先の QName を確かめるだけで、dirty の付け方は旧経路と同じ（`mark_path_dirty`）。
  呼び出しの順序と値（`CellIndex` の `Display`）は同じ。早期 return は、旧経路でも何も書かず `sheet_data` も呼ばない場合に限られる。
- **プローブ**（コミットしていない一時テスト。`Workbook` の `insert_rows(1,2)`、`delete_rows(1,1)`、`insert_cols(1,1)`、`delete_cols(0,1)`、
  別シートに `Sheet1!B2+Sheet1!A3` を置き、検証は on）:
  - パニック無しで `Ok` になった入力:
    - 同じ `r` のセルが 2 つあり、両方に式がある
    - `x:` prefix 付きの `row`/`c`/`f`、prefix 無しの `c` の中の `x:f`
    - `sheetData` が 2 つ
    - `<f/>`、`t="dataTable"`、`t="array"`（ただし行削除と列削除の 2 操作だけは、次の箇条の拒否になる）
    - 別の名前空間の `f`、既定の名前空間を宣言し直した `row`
    - 行が順不同、同じ行番号の行が 2 つ、空の `row`
    - `sheetData` が無い
  - 拒否された入力。すべて `identical=true` で、拒否の種類は `validate` より前か、変更していないコードから出ている:
    - `r` が無い行、`r` が無いセル: `MissingReference`
    - 属性の順序を変え、空白を入れた行・セル（`r=" B2 "` を含む）: `FormulaScanFailed`（census が拒否するので、grid の経路には届かない）
    - extLst の中に `row`: `UnrewritableReference`
    - row の中に `mc:AlternateContent`: `FormulaScanFailed`
    - 配列の分割: `ArrayFormulaSplit`
    - dataTable の `r1` の削除: `ReferenceDeleted`
- **他の open PR**: `sheet_ops/grid.rs`、ADR-0024、`journal/tests/mod.rs` に触る open PR は無い。
- **CI**: この head で test/clippy/codegen 以外のジョブ（libreoffice、python、node、oracle の各 read-back）は緑。
  test/clippy/codegen はレビュー時点で実行中。マージの前に緑を確認すること。

## 手書き変異（PR のものとは別。`cargo test -p ooxml-xlsx --all-features --lib -- grid_walk structural sheet_ops`）

| 変異 | 結果 |
| --- | --- |
| `renumber`（path 版）の `spans` が空になる行で `remove_attr` をしない | killed: `structural_calc_tests::record_matches_sequential_on_fixtures`（`VERIFY_RENUMBER` の assert、grid.rs:562） |
| `renumber` の再利用バッファを `clear` しない | killed: bisim、oracle1、compaction、structural など多数（grid.rs:562） |
| 消える行の式セルを一覧に入れない（`row_number.is_some() &&`） | survived。等価と判断: `plan_formulas` が消えるセルに編集を作るのは `band.extent` の範囲書き換えだけで、範囲ごと消える場合は `None`、一部だけ消える場合は `ArrayFormulaSplit` で拒否される |
| 1 行目の式セルだけを一覧に入れる | killed: bisim、structural、compaction など多数（grid.rs:1137 の `VERIFY_FORMULA_PATHS`） |

## Findings

### m1（Minor）: `spans` を消す分岐を落とすのが `VERIFY_RENUMBER` の比較だけになっている
- 根拠: 1 つ目の変異を落としたのは、grid.rs:562 の比較 assert だけだった。出力を確かめるテスト（`grid_walk::column_ops_renumber_cells_and_spans`
  を含む）は、`spans` が空になって属性が消える場合を扱っていない。検証を off にした実行（`grid_walk` の off 側と measure）では検出されない。
- 修正案: `grid_walk` に、列削除で行の `spans` がすべて消えるケース（`spans="1:1"` の行で A 列を削除し、`spans` 属性が無くなることを確かめる）を 1 つ足す。

### n1（nit）: `GridPlan::formula_paths` の前提を doc コメントに書く
- 根拠: 一覧が正しいのは、`validate` から features ループまでの間に編集するシートの木が変わらない間だけ。
  この前提は、ADR の note と `edit_grid` の中のコメントに書かれているが、`GridPlan::formula_paths` の doc コメントには無い。
  将来この間に編集するシートへ書き込む処理が入っても、壊れたことに気付けるのはテストでの `VERIFY_FORMULA_PATHS` だけになる。
- 修正案: doc コメントに「`validate` の後に同じ木を書き換えないこと」の 1 行を足す（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
