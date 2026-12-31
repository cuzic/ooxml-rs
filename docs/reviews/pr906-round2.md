# PR #906 レビュー（Opus, round 2）

対象: impl/adr0041-move-journal @ cea77a4d6dbe2941a706d232720a17fddf77f040

## 結論（先に）
round 1 の M1 と m1・m2・m3・m5 は直っている。round 1 の変異 3 つ（逐次側の `OutOfOrder` の検査を外す、
`dimension` を空いた位置まで広げない、追跡中で書き換えたセルに `differs` を立てない）を入れ直すと、
どれも PR の範囲のテストで落ちる。修正コミットが新しく持ち込んだ Blocker・Major は無い。
`Pair::step` の assert で落ちる呼び出し元は無く、fixture を増やしたあとも skip_in_pr の到達フロアは満たしている。
m4 は #907 に回した（可）。**converged: yes**（Blocker 0 / Major 0 / Minor 0 / nit 2）。

## 前ラウンドの解消状況
- M1: 直った。`a_sheet_with_rows_out_of_order_refuses_the_move`（`tests/move_range_refusals.rs`）は、`OutOfOrder` と
  Err ⇒ byte-identical を確かめる。Journal 側の拒否表にも `OutOfOrder` の行が加わった。
  `grid/move_range.rs` L358 の検査を外すと、このテストが落ちる。そのとき逐次側の move は拒否されずに
  `moved: [(A1, D1)]` を返すので、この検査は効いている。
- m1: 直った。`a_rewritten_cell_the_session_wrote_back_is_in_the_changed_set` は、`journal/move_range.rs` L141 の
  `t.differs = true` を外すと、changed set から `0!E1` が消えて落ちる。
- m2: 直った。`a_fault_in_a_move_is_undone_by_replay`（fault-injection）。3 つの move とも `StructuralRebuild` で故障が起き、テストは通る。
- m3: 直った。fixture に `H5 = ABS(A1:A2)`（ImplicitIntersection）と `J6` のデータテーブル（`r1="H3"`、AttributeRef）を足した。
  拒否表にも 2 行を足した。PR で回るスイープのフロアも加わり、件数は name 3、cf 8、dv 8、shared group 133、ImplicitIntersection 9、AttributeRef 9。
- m4: #907 に回した（可）。
- m5: 直った。`Pair::step` は窓を超える move で assert して止まる。
- round 1 の確認事項「dimension の変異が PR の範囲で生き残る」: `the_dimension_grows_over_the_emptied_positions_of_the_block` が加わった。
  `.chain(scan.present…)` を外すと、このテストが落ちる。

## 修正コミットの確認（新しい問題探し）
- `Pair::step` の assert: `GenOp::Move` を解決する経路は `drive`（oracle1.rs L1681。先に `past_model_window` で読み飛ばす）だけ。
  ほかに `step` を呼ぶ箇所（`run`、ledger・copy の変異 oracle、poi、DT-3 の `step_gen`、range reads）は手書きの op か、
  move を引かない生成器を使う。bisim と truncate/fast は Journal に直接入れ、`Pair::step` を通らない。
  だから、この assert で main の CI が落ちることはない。
- fixture の追加が skip_in_pr のフロアに与える影響: `OOXML_FULL_ORACLES` は使わず、`skip_in_pr` を手元だけで外して 2 つのテストを回した。
  `the_generator_reaches_every_refusal_and_overlap_direction` の 1,500 回の内訳は accepted 744、OutOfSheet 461、Merge 79、Array 45、
  PartialReference 43、MultiCellHyperlink 15、OffSheet 10、no-op 99、4 方向の重なりは 41 以上、translate 373。どれもフロアを超える。
  `the_move_generator_logs_moves_and_each_case_replays` は drawn 194、logged 81（フロアは 40 と 20）。
  `the_decision_table_sweep_meets_oracle_1` は 223 件を受け入れ、161 件を拒否した（フロアは 150 と 30）。
- `refused()` の一般化（`later` を引数にし、エラー型で判定）: 既存の行の意味は変わらない。`OutOfOrder` の行の `later` に B5 を使う理由も、コメントにある。

## Findings

### n1（nit）: `move_workbook` の説明の表が古い
- 根拠: `journal/move_range.rs` L10–23 の表に、新しい `H5 = ABS(A1:A2)` と `J6` のデータテーブル（`r1="H3"`）が無い。
  `J6` は、保存してある `dimension`（`A1:H8`）の外にある。
- 修正案: 表に 2 つのセルを書き足す。`dimension` を `A1:J8` にするか、外にあるのは意図どおりだと 1 行書く。

### n2（nit）: スイープの「shared group」の分類が広い
- 根拠: `the_sweep_rewrites_…` は、Sheet1 の F 列のセルの書き換えを全部「shared group」として数える。共有グループではない `F5` も同じに数える。
  件数は 133 あるので、フロアの判定には影響しない。
- 修正案: `F2`〜`F4` に絞るか、名前を「column F」にする。

## 手元で回したもの
- `cargo test -p ooxml-xlsx-oracles --all-features --lib -- journal::move_range:: --test-threads=2`（14 passed）
- `cargo test -p ooxml-xlsx --all-features --test move_range --test move_range_refusals`（24 + 15 passed）
- 上の 2 つの skip_in_pr のテスト（`skip_in_pr` は手元だけで外した。`OOXML_FULL_ORACLES` は使っていない）
- 変異 3 つ（上記）。どれも落ちた。
- CI は、このレビューの時点でまだ走っていた（Rust ジョブは pending）。マージの前に全部緑になったことを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
