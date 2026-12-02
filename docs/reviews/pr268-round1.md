# PR #268 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2b @ d50d5dcbdb8cd25b97f8b5ff03392c6a665924e5
（J2b の差分 = `bfed04d4` と `fe348323`。J2c/J2d の差分は別にレビューする）

## 結論（先に）
converged: **yes**。Blocker も Major も見つからなかった。構造操作の記録は操作の前のベクタで
id に写され、保存時には生きている id だけが op の seq 付きで R3 に入る。`nothing_written`、
`needs_full_calc`（手動モードは保存時に適用）、calcChain、`dead_fx_changed`、C7、decision 7、
正規化読み取りは、どれもプローブで逐次側と一致した。作者が足した 2 つの述語規則は ADR-0024 R3 の
本文どおり。Minor は 1 件: J2d の `NoR2` テストを狭めた根拠が誤っていて、エポックをまたぐ kill は
作れる。

## 前ラウンドの解消状況
（round 1 なので該当なし）

## 確認したこと

- **oracle1_with_structural_ops を 2,000 ケース**（`OOXML_J2B_CASES=2000`、release）: pass、73 s。
- **生成ケースでの kill 率**（構造操作ジェネレータ、決定的に 300 ケース、release のプローブ）:
  `StructuralStripsDropped` 255/300、`ChainKept` 147/300、`NothingWrittenIgnoresStructural` 101/300、
  `DeadMarkDropsFx` 0/300、`C7SkipsCarried` 0/300。最後の 2 つは固定ケースだけで殺している
  （`mutant_dead_mark_drops_fx_is_killed`、`mutant_c7_skipping_…_is_killed`）。ADR はこの 2 つに
  生成ケースでの kill を求めていないので、指摘にはしない。round 8 M6 の「strip 記録を落とす変異は
  生成ケースで捕まる」は満たしている。
- **(1) 追記時**: `accept_structural` は shadow の操作が成功した後、ベクタが動く前に
  `take_structural_calc()` を呼び（`structural.rs`）、splice は構造サブステップごとに
  `accept_structural` を通るので、サブステップごとに記録が 1 つできる。シート操作は J2c の
  `Journal.calcs` に残る。リプレイは記録を作り直す。後で id が死んだ strip は `cell_index` が `None` を
  返して落ちる。プローブ（`insert_rows(0)`、元の行 1 を `delete_rows`、もう一度 `insert_rows`、
  そのあと italic）は全述語を通った。
- **(2) 保存時**: Journal の書き込みはキャッシュを持たないので `cached` は常に空。strip-later の
  seq 比較は C3c の汎用経路が持っていて、Journal からは通らない。構造操作で strip された後に数値を
  書いたセル（`insert_rows(0)` のあと `C2 = 42`）は `<v>42</v>` を保つ（`structural_deps` は保存時に
  式が無いセルを飛ばす）。ログは保存で空になり（`log.clear()`、`calcs.clear()`）、記録が 2 回
  適用されることはない。構造操作だけのログ、手動モード（`calcMode="manual"` に書き換えた oracle
  fixture、`insert_rows`）: 両側ともフラグ無しで、calcChain は両側とも消える。
- **(3) 述語規則**: 「carried content mark は R3 のシードになる」は R3 の Seeds 節
  （"a carried content mark counts"）そのもの。「構造操作が消した式セルは、それだけではフラグを
  立てない」は R3 のフラグ節の 3 条件（strip、セル書き込みによる式集合の変化、`needs_full_calc`）と
  同じで、ADR 自身が "main removes calcChain there without setting the flag" と書いている。
  ADR-0018 §3.7 の "any formula among the op's dependents" は `needs_full_calc` の側の条件で、
  逐次側も Journal 側も同じ `grid.rs` のコードで記録する。プローブ（逐次側と Journal を両方確認）:
  単独の `=1+1` を `delete_rows` → 両側ともフラグ無し・calcChain 無し。同じ式を上にずらすだけ →
  同じ。2 シート（他シートに `2+2`）で同じ削除 → 同じ。先に `set_number(A5, 3)` してから削除 →
  両側ともフラグあり（`dead_fx_changed`）。新しい式を書いてから、その行を削除 → 両側ともフラグあり。
  oracle fixture で、何も読まない `A5` の行や `C1` の行を削除 → 両側ともフラグあり（ほかの式が
  依存側にあるため）。
- **(5)** C7 と後のエポックのスナップショット（固定ケースと変異）、decision 7（`attr_rule_ignoring`、
  rows のみ、hook で kill）、正規化読み取り（`NormMutant::NoStructural`）は確認した。シートをまたぐ
  carried セル（`A1` 5、Sheet2 で `insert_rows`、`A1` を 1 に戻す）は両側ともフラグあり・calcChain あり
  で、全述語を通った。

### ADR の J2 固定ケース（rounds 7–10、revision 8）とテストの対応

| ADR の項目 | テスト |
| --- | --- |
| R7 M3: 構造操作の strip 記録、式が動いた後の calcChain | `a_moved_formula_drops_the_calc_chain`、`structural_strips_hold_through_row_and_column_ops`、変異 `ChainKept`、`StructuralStripsDropped` |
| R7 m2: 構造削除の後の `sst/@count` | `deleted_shared_string_cells_are_counted_directly`、`a_structural_only_log_cross_checks_the_sst_count`（変異は対象外と記録済み） |
| R7 m3 / R9 m3: 後のエポックのスナップショットに戻ったセルの C7 | `restored_to_a_later_snapshot`、`mutant_c7_skipping_…_is_killed` |
| R8 M3: `insert_rows` をまたぐ `F20` | `a_cell_written_across_an_epoch_stays_in_the_dimension`、`a_carried_cell_keeps_its_mark_and_its_dimension_row` |
| R8 M6: 構造方向、位置依存の fixture | `position_steps` の固定ケースと生成ケース（上の kill 率）。3-D 範囲は flat fixture の外（J2h の判断）で、`by_id.rs` と `sheets.rs` が持つ |
| R8 m1: `move_sheet` と 3-D 範囲、`delete_sheet` の calcChain | `sheets.rs`（J2c）。保存時の適用は J2b の `sheets.rs` の追加分 |
| R9 M1: 別シートの `MATCH(7,B!A:A,0)`、定数、`insert_rows(B)`、元の式に戻す | `match_over_a_shifted_column_has_no_cache_after_the_formula_is_written_back`、`a_reference_that_shifts_…` |
| R10 m3: キャッシュ無しの `=B!A1` と `insert_rows(B,0,1)` | `an_uncached_formula_on_another_sheet_still_sets_the_flag` |
| Rev 8 R3 calcChain（`adr_dead_mark_drops_fx`） | `a_dead_cell_that_lost_its_formula_drops_the_calc_chain`、変異 `DeadMarkDropsFx` |

対応の無い項目は無い。

## Findings

### m1（Minor）: `NoR2` を「エポックをまたぐと見えない」とした根拠が誤り。エポックをまたぐ kill は作れる
- 根拠: テストのコメントと ADR の J2b note は「F に構造操作があると、その記録がノイズセルの
  依存先を両方の実行で strip するので、`NoR2` は見えない」としている。これが成り立つのは、
  oracle 11 のジェネレータの構造操作が常に Sheet1（ノイズセルと同じシート）を対象にしていて、
  §3.7 によって Sheet1 を参照する式がすべて strip されるからにすぎない。`splice.rs` の `drive` を
  使ったプローブ: F = `[Num(0,5,1), insert_rows(Sheet2, 5, 1), Num(6,5,2)]`、ノイズセル `A1`
  （依存先は `C1`、`C2`、`Sheet2!A1`。どれも Sheet2 の行を参照しない）。閉じたブロックを操作の前
  （`a=b=0`）に置いても後（`a=b=3`）に置いても、変異無しでは F と L がバイト一致し、`NoR2` では
  一致しない（`C1`/`C2`/`Sheet2!A1` が strip され、フラグが立つ）。つまり、構造操作を含む F で
  `NoR2` は殺せる。
- 修正案: `mutant_r2_removed_is_killed_in_an_epoch` に「構造操作を Sheet2 に置いた F」の場合を
  足して、エポックをまたぐ kill を戻す（または oracle 11 のジェネレータに Sheet2 への構造操作を
  入れる）。テストのコメントと ADR の note の「not visible」の文を、Sheet1 の操作に限った話に直す。

### n1（nit）: 生成ケースで殺せない J2b の変異
- `DeadMarkDropsFx` と `C7SkipsCarried` は構造操作ジェネレータの 300 ケースで 0 回しか殺せない。
  固定ケースでは殺している。J2e の受け入れ表で、この 2 つが固定ケースだけで殺されていることを
  書いておくとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
