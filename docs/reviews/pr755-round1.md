# PR #755 レビュー（Opus, round 1）

対象: test/journal-dt2-dt3 @ 100ab1b3178e00384db8c814a5dc93ec84aff66c

## 結論（先に）
DT-2（82 行＋`dt2_direct`／`dt2_group_table`）と DT-3（86 行）は、PR で skip する予定の
`the_generator_accepts_every_part_two_barrier_kind`、`the_generator_hits_every_op_family_and_some_refusals` の barrier 部分、
`the_structural_generator_draws_*`、`the_structural_generator_accepts_and_refuses_structural_ops` が見ていた種類・拒否・replay を、
固定の行と明示した期待値で置き換えている。主張どおり 29 個の mutant が名指しの行で落ち、行で殺せない 10 個はすべて
PR でも走る決定的なテストで殺されている。食い違い 3 件の解釈も逐次 API のコードと一致する。**converged: yes**。

## 確かめたこと
- 手元（`tools/heavy.sh`、debug、`--all-features`、1 スレッド、負荷平均 40 前後）: `oracle1::table::dt` 7 本が通過（74 秒。負荷が高い時間帯）。
- mutant の落ち方を `--nocapture` の panic 文で確認した。どれも mutant の効く場所で落ちており、前提の失敗などの「無関係な落ち方」は無い。例:
  - `NoKey` → `row dt2/merge/free: barrier keys`（left: `[]`）
  - `ReplayCanonical` → `row dt2/validation/lower_case_range: seq 1 input_of`
  - `AllowUnsalted` → `dt2_direct` の `protect_sheet_unsalted` が `Err` にならない
  - `NoCounterAdvance` → `row dt3/rows/insert_twice: an id was issued twice`
  - `RestoreClearsCarried` → `dimension: sheet 0: F20 is outside A1:C5`
  - `DropCarriedStyleSeeds` → `row dt3/rows/style_seed_across_insert: the seed was dropped`
  - `ReuseDeadId` → `row dt3/sheet/add_delete_add: a dead sheet id is live again`
  - `TabColorNoOpLogged` → `row dt3/tab_color/same_again: outcome`（`Accepted` が出る）
  - `CopyMapsFutureStrips` → `row dt3/sheet/copy_then_row_insert: replay changed the records`
  - `TabColorByIndex` は mutant のコード自身の index 範囲外 panic（`tab_color.rs:47`）で落ちる。殺しとしては有効。
- 食い違い 3 件（作者は実行結果が正しいと判断）:
  - `merge_clearing/shared_group`（Group の `C2:E3`）: `range.rs` の `merge_clearing` は隠れるセルに shared master があれば
    `SharedFormulaMaster` を返す。master は `D2`（隠れる側）。`SharedFormulaMaster` が正しい。
  - `hyperlink/range_over_merge`（`B4:C4` は Oracle fixture の結合範囲）: `hyperlink.rs:203-205` は「結合範囲に掛かり、アンカー 1 セルでない」範囲を
    `MergedCell` で拒否する。正しい。ADR-0024 §4.5 と oracle 1 (i) で Journal 側も同じ拒否になる。
  - `view_selection/no_panes` の `InvalidSetting` は split の後の行（`after_split`）と対で入っており妥当。
- 行で殺せない 10 個は、すべて決定的（proptest・`TestRunner` を使わない）なテストで殺される。#739 作業 7 の skip 対象（網羅・分布の確認）ではない:

  | mutant | 殺すテスト |
  |---|---|
  | NoRecover | `journal/tests/structural.rs` `mutant_a_shadow_kept_after_a_failure_is_caught`（`cfg(feature = "fault-injection")`。CI は `--all-features`） |
  | EchoKeptOnDelete | `journal/tests/sheets.rs` `mutant_an_echo_not_ended_on_sheet_deletion_is_caught` |
  | EchoKeptOnTableRename | `journal/tests/tables.rs` `a_rename_ends_the_echo_of_a_session_formula_it_rewrites` |
  | HeaderEchoKept | `journal/tests/tables.rs` `mutant_header_echo_kept_is_killed_by_the_b2_case` |
  | NameScopeByIndex | `journal/tests/names.rs` `mutant_name_scope_by_index_replays_onto_another_sheet` |
  | AutofilterNoEpoch | `journal/tests/names.rs` `round_9_m1_filter_database_variant` |
  | TableRenameNoRecord | `journal/tests/tables.rs` `mutant_table_rename_no_record_keeps_the_stale_cache` |
  | TableNoEpoch | `journal/tests/tables.rs` `the_round_9_m1_shape_across_a_table_rename` |
  | HeaderNotTarget | `journal/tests/tables.rs` `mutant_header_not_target_is_killed_by_oracle_1` |
  | CopySkipsResultCells | `journal/tests/copy.rs` `round_2_m1_the_copy_strips_array_result_cells` |

- 行の黙った skip は無い: `dt2_rows().len() == 82`、`dt3_rows().len() == 86`、DT-2 は呼び出し名 38 種を assert。各行は期待値
  （`Accepted`／`Refused(variant)`／`NoOp`、R2）を `assert_eq!` し、前提の op は `observe` が受理を要求する。
- 置き換え元の floor との対応: part two の 24 種はすべて `Accepted` の行がある。旧 barrier 部分の 10 種（`hyperlink+text` を含む）も同じ。
  コピーの of_session／GUID／recorded strips／inherited marks、tab colour の sheet op の後、name の logged／refused／no-op はそれぞれ行と assert がある。
- 引用: ADR-0031 §2.1（新しい拒否なし）、§2.5（no-op は記録なし）、§6.2／§6.3、ADR-0024 §4.1・§4.5・§5.1・§9.2・§9.3 は本文と合っている。
- 他の open PR: #752 は `oracle1.rs` に触るが `BarrierCall` は変えない（DT-2 の 38 種の assert には影響しない）。

## Findings
### m1（Minor）: DT-3 の structural 行が Sheet2 への挿入と Sheet2 の列 op を含まない
- 根拠: 置き換え元 `the_structural_generator_accepts_and_refuses_structural_ops` は (行/列 × 挿入/削除 × sheet) を 6 種以上要求する。
  DT-3 の structural 行は Sheet1 の 4 種と `rows/sheet2`（Sheet2 の行削除）の 5 種だけ。
- 修正案: `st(true, true, true, …)` と `st(true, false, …, …)` の行を 1 本ずつ足す（Position fixture）。

### n1（nit）: `sheet/delete_base_sheet` の `NoOp` は Journal ではなく生成器（`SheetG::input` が `None`）を見ている
- 根拠: `SheetG::input` の `4 | 5 => return None`。Journal の挙動は何も確かめていない。
- 修正案: 行を消すか、doc に「生成器の前提の確認」と書く。

### n2（nit）: `table/column_rename` が見出しセルの carried を assert しない
- 根拠: 置き換え元 `the_structural_generator_draws_table_renames` は `headers >= 5` を見る。挙動自体は `mutant_header_not_target_is_killed_by_oracle_1` が守る。
- 修正案: 任意。`p.j.carried` に見出しセルがあることを 1 行で assert する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
