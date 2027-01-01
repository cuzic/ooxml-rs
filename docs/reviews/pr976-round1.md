# PR #976 レビュー（Opus, round 1）

対象: test/pptxgenjs-harness-gaps @ 232553b1a2f0c2479091de8eb00a05df4b23c3e5

## 結論（先に）
新しい known 3 件（fillRect、prstDash solid、body-rtl-col）は値の条件付きで、既定値以外は fail になる。`set_cell_edge_full` の変更も PowerPoint の保存形と上流に合っている。
ただし dump.py はセルの結合属性を `a:tcPr` から読んでおり（正しくは `a:tc`）、結合は比較されていない。そのうえで `empty-text-body` を表のセルに広げたため、ours が結合を丸ごと落としても差が 0 件になる（M1）。
converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## Findings

### M1（Major）: 表のセルへの `empty-text-body` で、結合の欠落が採点から見えなくなる
- 根拠: `dump.py` の `cell_of`（`gridSpan`/`hMerge`/`vMerge`）は `tcPr.get(...)` で読んでいる。これらは `a:tc` の属性なので、常に null になる（`rowSpan` は読んでいない）。
  両 deck の demo_table の dump では、全セルが `[gridSpan, hMerge, vMerge] = [null, null, null]` だった。
  main では、隠れセルの空の txBody の差（demo_table で 41 件）と、隠れセルの罫線の差（約 90 件）が、結合の形の違いを示す唯一の信号だった。この PR はその両方を消している。
  プローブ: `ours-demo_table.pptx` の slide2/3 から `gridSpan|rowSpan|hMerge|vMerge` を全部消して dump し、上流と比べた。差は 0 件だった（元の ours との比較でも 0 件）。
  結合が無くなると、本文が 1 列に押し込まれ、隠れていたセルが空のセルとして現れる。見た目の差が pass になる。
- 修正案:
  - `cell_of` は `gridSpan`/`rowSpan`/`hMerge`/`vMerge` を `tc` から読む。
  - 表のセルへの `empty-text-body` は、両側が隠れセル（`hMerge` か `vMerge`）の場合に限る。
  - 結合を消した ours が fail になる dump 経由の試験を足す。

### m1（Minor）: ADR-0012 の note が挙動と食い違う
- 根拠: `docs/adr/0012-pptx-phase2-slides-and-shapes.md` の「Post-acceptance note — ADR-0037 harness differences」は、`set_cell_edge_full` を「`set_cell_edge` with the outline written in full」とし、「`set_border`, `set_cell_edge` and `set_borders` are unchanged」と書いている。
  この PR で、結合範囲では origin だけに書くようになった。一方、`set_cell_edge` は `border_cells` で隠れセルにも書く。PR 本文には記録されているが、ADR の note は古いままになっている。
- 修正案: 同じ note に、結合範囲の辺は origin にだけ書き、隠れセルには書かないこと（#973）を 1 文で足す。

### n1（nit）: `shape-line-solid-dash` の前提（p:style が無く、placeholder でもない）が規則の条件に入っていない
- 根拠: `line.dash` の規則は、`slides.*.shapes.*` の全 sp に掛かる。dump.py は `p:style` を読まない。
  線の dash を p:style の `lnRef` か、layout の placeholder の `a:ln` から継ぐ shape では、null と solid の描画が変わる。
  いまは上流も ours も p:style を書かない（上流の dist に `p:style` は無い）。ours の master placeholder は line を受け付けない。したがって、この差には現状では到達しない。
- 修正案: reason にこの前提を明記する。または規則を `placeholder === null` の shape に限る。

### n2（nit）: `set_cell_edge` と `set_border` は、colspan の右辺をいまも隠れセルにだけ書く
- 根拠: この PR の理由づけ（PowerPoint は結合セルの外周を origin から読む）が正しいなら、公開 API の `set_cell_edge` と `set_border`（ADR-0013 §3）にも同じ見た目の欠けがある。既存の挙動で、この PR の範囲外。
- 修正案: follow-up の Issue にして、実機（PowerPoint と LibreOffice）の描画で確かめる。

### n3（nit）: #975 と衝突する
- 根拠: #975 も `known-differences.json`、`scoreboard.mjs`、`harness.test.mjs` を変えている。後からマージする方は、`scoreboard.mjs --check` を取り直す必要がある。

## 確かめたこと（問題なし）
- known の条件（合成した dump と手で書き換えた出力で確認）:
  - 問題なく通る: `rtlCol="0"` と null、fillRect null と全部 0、dash solid と null。
  - fail になる: `rtlCol="1"`、rtlCol と numCol が両側にある場合、fillRect の `l=1`、fillRect の `l="0"`（文字列）、上流 null と ours solid（逆向き）、sysDash。
  - 実ファイルでも確かめた。ours の image の `a:fillRect` に `l="5000"` を付けると `fillRect.l 0 != 5000` が出る。上流の text の `rtlCol="1"` は `bodyPr.other` の差として出る。
- prstDash: 上流は `addShape` と `addText(shape: LINE)` で `dashType || 'solid'` を使う（dist 2208, 2551）。p:style が無ければ、ln に prstDash が無い線は実線になる。theme の lnStyleLst は p:style を介さないと効かない。
- `equivalent` の JSON 比較: スカラーでは `===` と同じ結果になる（`1` と `"1"` は区別される）。オブジェクトはキーの順序まで一致を要求するので、誤る方向は fail 側だけになる。dump.py の dict の順序と規則の順序は一致している。
- `set_cell_edge_full`:
  - origin は `merge_at` から取るので、横結合、縦結合、両方向の結合で同じように origin に書く。
  - `reference/fixtures/pptx/poi/table_test2.pptx` では、`gridSpan` の origin に lnL/lnR があり、隠れセルは `<a:tcPr/>` だった。縦結合の lnB の実例は fixture に無い。上流も隠れセルには `<a:tcPr/>` を書く。
  - 呼び出し元は `crates/ooxml-pptx-wasm/src/deck.rs:747` だけで、origin のセルだけを訪れる。
  - 拒否（`CellNotFound`、線幅 -1）は `edit` の前に返るので、byte-identical のテストがある。
  - `cargo test -p ooxml-pptx --test tables` は 29 件すべて通った。
- M1 10/10、all 10/81 を再現した。`scoreboard.mjs --check` と `harness.test.mjs` 6/6 も通った。
  規則を 1 つずつ外すと、M1 で効いているのは fillRect（demo_image 3 件）、dash（demo_shape 1 件）、rtlCol（多数）、empty-text-body（shape 7 件、image 4 件）だった。どれも描画を変えない差だった。
  demo_table の 41 件（empty-text-body）は、上流に body が無いセルだけだった。ただし、それが隠れセルかどうかは M1 のとおり dump からは判定できない。
- 未確認: LibreOffice はこのマシンに無いため、結合セルの罫線の描画は確かめていない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 3）
