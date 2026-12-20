# PR #648 レビュー（Opus, round 1）

対象: impl/xlsx-row-move-r1 @ 34cb0762e612d8bab6465e5611cea2f01a8d60cc

## 結論（先に）
R1 の移動（census の slice、行索引）が作り直した結果とずれる入力は、見つからなかった。調べたのは次の入力:
共有式（master の削除、グループの分断、master だけが残る場合）、配列式、`#SPILL!`、strip、
ほかのシートからの参照、条件付き書式・入力規則・結合、セッションでの書き込みのあとの行操作、空行や `ht` だけの行、
`r='…'` や `r = "…"` の綴り、最終行の付近、そして変わった式の文字列（`&amp;`、CDATA、`xml:space`、`&#13;`）。
それぞれを 3 つの方針（Strip、KeepStale、Deferred）で回し、`VERIFY_NARROW`/`VERIFY_ROW_SHIFT` と
`NARROW_OFF` との出力の一致で確かめた。手書きの変異は 5 つ入れた。2 つは検査が落とし、1 つは R1 を通ったかの判定で落ち、
2 つは今の派生状態では区別できない（同値な変異）。converged: **yes**（Blocker 0 / Major 0）。
ただしレビューの時点で CI の `test, clippy, codegen --check` は pending だった。マージ前に緑を確かめること。

## 前ラウンドの解消状況
round 1 なので無い。ADR のレビュー（round 4 M1、round 5 m1〜m3、n1）が実装でどうなったかは次のとおり:
- round 4 M1 / round 5 m1（`ambiguous_group`）: `..*c` で古い entry の値を持ち越している。曖昧なグループがあると
  行操作は `Err(UnrewritableReference)` になり、出力はバイト単位で入力と同じ。テストは
  `an_ambiguous_group_refuses_the_row_op` で、曖昧なグループが編集中のシートにある場合と別のシートにある場合の両方を見ている。解消済み。
- round 5 m2（`at` の保持）: `formula_paths` が `ats` も返し、apply の中で `patches` を使い切る前に
  `RowMove::edits` へ移している。解消済み。
- round 5 m3（`f` が 2 つあるセル）: `validate` の walk が `double_f` を数え、その場合は fallback する。変異
  `RowDoubleFMoved` はテストで落ちる。解消済み。
- round 5 n1（削除される行に入った strip の位置）: `after(c.at)` が `None` の entry を先に捨てるので、
  strip の判定に届かない。解消済み。

## 確かめたこと
- **strip を旧位置で判定すること**: `plan_strip` の `planned.cells` は旧座標で、census の entry も旧座標（`c.at`）。
  band は単射なので、「旧位置で引く」と「移動後の位置で引く」は同じ集合になる。違うのは削除される位置だけで、
  これは `after` が先に除いている。`strip.cells` と `strip.sheets` は同じ `positions` を unzip した値で、
  `strip_cells` が実際に消す集合と一致する（`edit.rs:1885-1887`）。`strip_cells` は `v`、`is`、`t` を全部消すので、
  scan の `has_cache`（`v`/`t`/`is`）と `spill_error` を下げるのは正しい。
- **`Some(None)`（ref の削除）**: master だけが残ってグループから外れる場合（`B2:B3` のうち row 3 を削除）に、
  `Normal`/`range: None` になり、検査を通る（probe p6）。この経路を壊す変異 ME（`None => c.range`）は
  `the_plan_edits_update_the_moved_entries` が落とす。
- **最終行**: 行 1048576 のセルがある状態での `insert_rows` は `Err` で、出力はバイト単位で入力と同じ。その付近の
  削除や挿入は R1 で検査を通る（p2）。`RowMove::after` の `.ok()` は `ShiftOffSheet` を「削除」とみなすが、
  `validate` が全セルを `band.cell` で先に拒否するので、この経路には届かない（下の n1）。
- **fallback**: 判定は列操作、`double_f`、`implicit_references`、索引が `Err` または `CellsOutOfOrder`、
  `wrapped_grid`。さらに `rebuild_narrow` の側で `block`/`bx_any` を見ている。ブック全体の作り直しへ落ちるのは
  main と同じ経路で、安全側。R1 を通らない場合にほかのシートの narrowing も失うのは性能だけの問題で、正しさには関わらない。
  `formula_census` 側の `reuse` filter（`maps_sheets`、`dynamic_cms`）で外れた場合は、
  `reused == false` なので移した索引も入れない。これで整合する。
- **検査が本当に R1 の経路を見ているか**: `verify_narrow` は census を fid ごとに `Debug` で比べ、
  さらに `census_dump`（by_pos、vm、implicit、block、bx、cms、disturbed）、文脈、索引の `dump()`
  （`sd_len`、item、`wrapped_grid`）、移した索引の `stored_columns` を比べている。変異 MC（`sd_len` を減らさない）は
  8 件のテストで落ちる。`check_touched` に渡す before は `apply_registry_edit` の直前に
  `census_revs()` で取っている。それより前の計画段階には census シートへの書き込みが無いので、取る時点は正しい。
- **Journal**: shadow、replay、`truncate` はどれも `edit_grid` を通るので、同じ R1 を通る。Journal のモデル
  （epoch、id、save、rebase）には差分が無い。Deferred で R1 を通ることは `the_shadow_takes_r1_under_deferred` と
  probe（3 つの方針）で見た。長い oracle（12s、13s、2,000 ケース）は PR 本文の結果を読んだだけで、自分では回していない。
- **計測の読み方**: rebuild のフェーズは 440–474 ms から 26–47 ms に下がった（約 0.41–0.43 s）。op 全体は
  0.37–0.43 s 下がっていて、ほぼ rebuild の差で説明できる。2 回目の op も同じだけ下がっている
  （計画からの更新が census の scan の代わりになるという §8 の主張と合う）。main と R1 を別の target で交互に計測し、
  負荷平均は 5–10 で記録がある。save と rebase は変わっていない。read count の変化（`[1,3,1,3]` → `[0,1,1,2]`）は、
  ブック全体の load が消え、Sheet1 の scan と索引の構築が消え、書き換えられた Sheet2 の scan と、op 自身の
  `ensure_index` 2 回が残る、という説明と合う。
- **他の open PR との干渉**: `sheet_ops/grid`、`workbook.rs`、`index.rs`、`rebase.rs` に触る open PR は無い。

## 手書きの変異（PR の `Hook::Row*` 14 個とは別のもの）
どれもスクラッチのクローンで入れて、元に戻した。

| ID | 変異 | 結果 |
|---|---|---|
| MA | `rows_readable` が行ごとの `cells` を見ない（`self.rows.is_ok()`） | killed: `out_of_order_rows_and_cells_fall_back`（`ROW_MOVED == 0` の判定で。検査では落ちない。m2 を参照） |
| MB | `delta != 0` のときに sst の part を `touched` に入れない | **survived**（row_move/narrow/read_counts/structural/probe の 174 件）。共有文字列の項目のキャッシュは count が変わっても同じなので、`kept_sst` の比較も一致する。今の状態では同値（m1） |
| MC | `rows_moved` が `sd_len` を減らさない | killed: 8 件（索引の `dump` の比較） |
| ME | `reference: Some(None)` を無視して古い `range` を残す | killed: `the_plan_edits_update_the_moved_entries`（このテストだけ） |
| MD | `features::relationships` が書き換えた `.rels` を `touched` に入れない | **survived**（row_move と probe）。`.rels` は `side_touched` を通じて文脈を捨てるためだけに使われる。ハイパーリンクの付け替えは `SheetContext`（merges、tables、pivots、query_table）を変えないので、今の状態では同値（m1） |

## Findings

### m1（Minor）: `touched` に入れている非 census の part（sst、付け替えた `.rels`）には、外すと落ちるテストが無い
- 根拠: 変異 MB と MD が生き残る。`check_touched`（G3）が見るのは `census_revs()` の `SheetKind::Worksheet` だけ
  （`workbook.rs` の `census_revs`）で、sst、`.rels`、calc chain の漏れはこの検査に出ない。今の派生状態では
  漏れても結果がずれない（同値）ので、挙動は正しい。ただ、将来 `SheetContext` か shared-string のキャッシュが
  これらの part を読むようになったとき、守りが無い。
- 修正案: ADR-0033 の note に「sst と `.rels` を入れるのは保守的な措置で、今は観測できない」と 1 行書く。
  あるいは `row_move.rs` に、ハイパーリンク（`#Sheet1!A10`）を付け替える行操作の fixture を足して、
  R1 を通ることと出力の一致だけでも固定する。

### m2（Minor）: `CellsOutOfOrder` の fallback を、検査そのものでは確かめていない
- 根拠: 変異 MA を落とすのは `ROW_MOVED == 0` の判定だけで、`VERIFY_ROW_SHIFT` は通ってしまう。fixture の行
  （`B5` の式、`A5` の値）には式が 1 つしかないので、位置で並べ替えても fid の順は変わらない。fallback が要る理由
  （位置順と文書順が違う）が実際に効くのは、1 つの行に式が 2 つ以上逆順に並ぶ場合。
- 修正案: fixture を `<c r="C5"><f>1+1</f></c><c r="B5"><f>2+2</f></c>` のように、式を 2 つ逆順に置く形へ変える。
  そうすれば、fallback を外したときに検査も panic する。

### n1（nit）: `RowMove::after` の `.ok()` が `ShiftOffSheet` を黙って「削除」に変える
- 根拠: `row_move.rs` の `self.band.cell(at).ok().flatten()`。今は `validate` が先に拒否するので届かない（probe p2）。
- 修正案: `debug_assert!(self.band.cell(at).is_ok())` を置くか、届かない理由をコメントで 1 行書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）。Minor と nit は follow-up でよい。
マージ前に CI の `test, clippy, codegen --check (Rust 1.99)` が緑であることを確かめる（レビューの時点では pending）。
