# PR #182 レビュー（Opus, round 1）

対象: fix/xlsx-ej-oracle1-style-content @ 2d0abaf56c6e9b4a9173738178200d3b8558ce94

## 結論（先に）
converged: no。`registry_cell_state` の修正と読み取り API の変更自体は owner 決定どおりで、
oracle 1（`OOXML_J0_CASES=1000`）も fixed_46/47 とその変種（列既定・パッチ・Base セル/セッション作成セル、R1/R2）も通る。
ただし「無い → 有る」をつくる**内容書き込み**（`set_number`、`write_cells` など）が行・列の既定から始まらず、
新しいセルが xf 0 になる。これまでは読み取り側の継承がこれを隠していたが、この PR で表に出た。
ExcelJS 互換テストの期待値は、その誤りに合わせて書き換えられている（M1）。
もう 1 つ、`reset_merge_follower_styles` は、`s` の無い既存セルがまだ継承すると仮定している（M2）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: 内容書き込みで作られたセルが行・列の既定を受け継がない（新しいセルが xf 0 になる）
- 根拠: 使い捨てのプローブ（コミットしていない）。`Workbook::new()` に bold の xf 1 を作り、
  `set_row_style_index(5, 1)`（または `set_column_style_index(1, 1, 1)`）を設定する。
  そのあと、まだ無い B6 に `cell_mut(5,1).set_number(1.0)` し、C6/B7 に `write_cells(&[… CellWrite::Number …])` する。
  - 保存結果は `<c r="B6">`、`<c r="C6">`、`<c r="B7">` で、どれにも `s` が無い。
  - `effective_cell_style_index` は `Some(0)` を返し、`cell_font(..).bold` は `false`。行の場合も列の場合も同じ。
  - 同じ位置で、まだ無いセルに `set_datetime` すると、行・列の既定（fontId=1）から始まる（M4b テストの D6/B7）。
    つまり、同じ「無いセル」なのに、作るときの setter によって結果の見た目が変わる。
  - main では読み取りが行・列の既定へ落ちていたので、`set_number` の後に `cell_font` を読むと bold だった
    （ファイルの中身とは食い違っていたが、Rust API の中では一貫していた）。
    この PR で読み取りはファイルどおり（xf 0）になり、書き込み側の欠落がそのまま API の挙動として見えるようになった。
  - Excel は、書式の付いた行・列に新しくセルを作るとき `s` を書く。ExcelJS も、新しいセルに行・列のスタイルを写す。
    ところが `packages/xlsx/test/browser.html` の期待値は、これと逆向きに書き換えられている。
    - 1849 行の `getColumn(1).numFmt='0.000'` の後の `getCell('A2').value = 14` で、`A2.numFmt === undefined` を期待している。
    - 1886 行の A6、および B10/B11/B12/B13 は、どれも列・行のスタイルを設定した**後に**作ったセルなのに、
      `undefined` を期待している。
    - 元のメッセージは「existing and future cells」だった。将来のセル（これから作るセル）の期待が黙って反転している。
    - 現在の Rust の返り値とは整合しているが、ExcelJS 互換ではない。
  - ADR 注記には「the row/column default applies only when no cell element exists」とあるが、
    内容 setter で作ったセルはこれに当てはまらない。
- 修正案: 内容書き込み（単発の setter と `write_cells` / `write_cells_with_styles` のうちスタイル指定が無いもの）が、
  まだ無いセルを作るときは、`s = missing_cell_style(..)`（0 でなければ）を書く。
  Journal の shadow（R1/R2）にも同じ規則を入れ、fixed ケースを追加する（例: `set_number(B7)` で `s` が付き、その後 `set_datetime`）。
  ExcelJS テストの「将来のセル」の期待値（A2、A6、B10〜B13）は、行・列のスタイルを読む形に戻す。
  内容書き込みは xf 0 のままにする、という判断を owner がするなら、それを ADR 注記と PR 本文に明記し、
  ExcelJS 互換から外れることを記録する。

### M2（Major）: `reset_merge_follower_styles` が `s` の無い既存のフォロワーを「継承済み」として飛ばす
- 根拠: `crates/ooxml-xlsx/src/range.rs:641` の `if cell.raw().attr(sml::Cell::ATTR_S).is_none() { continue; }`。
  プローブの条件:
  - 行 6 に xf 1（`customFormat`）を設定する。
  - C6 は `s` 無しで既存、D6 は `s="0"` で既存、E6 は無い。
  - `merge_preserving_covered_values("B6:E6")` してから `reset_merge_follower_styles(B6:E6)` する。

  結果:
  - C6 は `s` 無しのまま、`effective_cell_style_index` = `Some(0)`。
  - D6 は `s="1"` になる。
  - E6 は無いままで、行の既定 1 を表示する。

  同じ「継承に戻す」操作なのに、C6 だけが xf 0 に残る。
  wasm の `unmerge_intersecting`（`crates/ooxml-xlsx-wasm/src/lib.rs:1089`、ExcelJS の unmerge）がこの経路を通る。
- 修正案: `s` が無いことを「継承済み」とみなさない。既存のフォロワーで、表示上の xf（`s` が無ければ 0）が
  継承されるべきスタイルと違うものには、すべて `StyleRequest` を出す。
  行・列の既定のある行で、`s` の無い既存フォロワーを使うテストを追加する。

## 確認したこと（問題なし）
- `OOXML_J0_CASES=1000 cargo test -p ooxml-xlsx --lib journal::tests::oracle1`: ok（2 passed、79.6 s、新しい seed は無い）。
- `journal::tests::fixed::*`（fixed_46/47 を含む 47 件）は通る。一時的に足した変種もすべて Pair（sequential と shadow）で一致した。
  - Base の `s` 無しセル（B1、B4。太字の列 B）に、`StyleIndex(0)` と Font/NumFormat/DateTime をいろいろな順で適用。
  - セッションで作ったセル（B7、C6、B6）に、`num` → `StyleIndex(0)` → Font/NumFormat。
  - fixed_47 の列既定版（`set_column_style_index`）に、パッチ/DateTime を適用。R2 で restore する経路を含む。
- `copy_merge_style` は、`effective_cell_style_index` が `None` のときだけ行・列へ落ちる。新しい規則と整合している。
- Err ⇒ byte-identical: 変更は style を導くときの基準だけで、拒否の経路には触れていない。
- 他の PR との干渉: #187 が `src/edit.rs`、#189 が `packages/xlsx/test/run-distribution.mjs` に触れるが、テキストの重なりだけで意味の衝突は無い。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 0 / nit 0）
