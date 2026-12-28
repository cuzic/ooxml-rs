# PR #733 レビュー（Opus, round 2）

対象: fix/xlsx-sst-count-scope @ fb75a0bdd5915a4a7e9770dec9c116fa74e0e3d7

## 結論（先に）
M1（`edited_shared` の走査範囲）と m2（U2 `scan_tree` の範囲）は直っている。6 種類の敵対的なシートで要素の削除（単独と 2 つ）と強制再描画を全通り試した。
`edited_shared` が `Some` を返した 1,109 件はすべて `scan_sheet` と一致し、`scan_tree` の 3 つ組は 3,175 件すべて `scan_sheet` と一致した。
データ損失と拒否の増減も round 1 の確認から変わっていない。残るのは、`sst_scan.rs` のテストを差し替えたことで、既定の名前空間の再宣言を見る guard の検出力が落ちた点（Minor）だけ。
converged: yes（Blocker 0 / Major 0 / Minor 1）。

## 前ラウンドの解消状況
- M1: 解消。`walk` は `path_level` で道の上の深さを渡し、`added`/`old_tag` は `Some(3)` だけを数える。`removed_text` は、道の外と `c` の内側では読まない。道の上では、開いた要素の深さをスタックで追う。
  round 1 のプローブは `removing_a_stray_shared_cell_keeps_the_count` として回帰テストになった（`VERIFY_SST_SCAN` を通る）。変異 `SstDeltaAnyDepth` も落ちる。
- m1: 解消。ADR-0006 に post-acceptance note、ADR-0032 の M4 行に定義を足した。
- m2: 解消。`scan_tree` は 1 回の walk で `(node, level)` を積み、`shared`/`shared_elsewhere` を分け、`max_s` は全深さで見る。`VERIFY_TREE_COUNT` は 3 つ組で比べる。
  手書きの変異（全深さを `shared` に入れる）は `shared_cells_outside_rows_are_not_counted`、`removing_a_stray_shared_cell_keeps_the_count` で落ちる。

## 確かめたこと（プローブ。コミットしていない）
- 用意したシート: round 1 の `dataValidation`/`extLst` のシート、`mc:AlternateContent`（row の中、`sheetData` の中、root の下で `sheetData` を包むもの）、
  接頭辞付きの SML（`x:worksheet`。既定の名前空間は別）、名前空間宣言を持つ row（`xmlns:p`、`xmlns="urn:o"`、`xmlns:y`=SML）と `c xmlns="urn:o"`、
  入れ子（`c` の中の `c`、`row` の中の `row`、`sheetData` の中の `sheetData`、root 直下の `row`/`c`）、コメントと CDATA の中の `<c t="s"/>`、
  `t=" s "`、`t="&#115;"`、`t="S"`、`q:t="s"`。
- 操作: 全要素パスの削除、続けてもう 1 つの削除（全組み合わせ）、`force_rerender`、別ノードのコピーの挿入。
- `edited_shared`: `Some` 1,109 件（削除だけ）がすべて、直列化した結果の `scan_sheet().shared` と一致した。`None` は 2,167 件（コピーの挿入はすべて、再描画は root タグの `xmlns` で）。
  名前空間を宣言する row の削除は `None` になる（`xmlns` の guard）。接頭辞付きの道の要素が消えたテキストにあるときも `None`。
  道の外での宣言（`ext xmlns="urn:o"`）の削除は `Some` で、値も正しい。
- `scan_tree` と `scan_sheet`: 直列化した結果を読み直した木で、`(shared, shared_elsewhere, max_s)` が全 3,175 件で一致した。
  別に、接頭辞付きのノードを宣言のスコープの外へコピーすると、木と直列化した結果が食い違う（72 件。`z:c` に束縛が無い）。これはプローブの使い方の問題で、core の既存の挙動であり、この PR とは関係ない。
- この PR の変更モジュールのテスト（`sst_scan`、`edited_shared`、`journal::tests::copy`、`registry::`、`read_counts`）を手元で回した: 120 passed。

## Findings

### m1（Minor）: guard の回帰テストを差し替えたことで、既定の名前空間の再宣言で値が誤る変異が生き残る
- 根拠: 旧テスト `a_removed_default_namespace_declaration_falls_back` は、`xmlns="urn:o"` を持つ `ext` を消していた。guard が無いと、値の比較で落ちていた（読み戻しが必要なことを、値で確かめていた）。
  差し替えた `a_removed_namespace_declaration_falls_back` は `xmlns:p` の row を消す。この row には接頭辞付きの要素が無いので、guard が無くても値は正しい。テストは `taken`（読まずに済んだシートの数）でしか落ちない。
  手書きの変異で確かめた:
  - guard を外す: 落ちるのは `taken` の比較（left 2 / right 1）だけ。
  - guard を `text.contains("xmlns:")` に狭める: この PR のテスト（`sst_scan`、`edited_shared`、`journal::tests::copy`）は全部通る。
    プローブでは、`<row xmlns="urn:o"><c t="s"/></row>` を消すと、差分は 3、走査は 4 になる。
  挙動は正しく、今の guard は `xmlns` をすべて見る。
- 修正案: `guarded_base` の Sheet1 に `<row r="3" xmlns="urn:o"><c t="s"/></row>` を足し、その削除が読み戻しになる（`taken` 1）テストを足す。
  `contains("xmlns:")` の変異が値の比較で落ちることを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
