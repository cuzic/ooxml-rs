# ADR-0031 レビュー（Opus, round 3）

対象: `plan/xlsx-journal-more-ops` @ `c54ac9ff0123cc5312809764323337ec63f2bfa8`
（`docs/adr/0031-xlsx-journal-more-ops.md`, revision 3）。
照合したコード（baseline と同じ main 上）: `edit.rs`（`structural_deps`、`structural_hit_cells`、`calc_strip_deps`、`plan_strip`、
`pending_strips`）、`journal/commit.rs`（`calc_inputs_before`、`structural_inputs`）、`journal/sheets.rs`（`add_chart_sheet` の
`calc_inputs_before(before)`、fresh run の長さ）、`journal/mod.rs`（`Carry`、`AxisVec::base(MAX_ROWS)`）。
範囲は round 2 の指摘の対応確認と revision 3 の差分（`785080c8..c54ac9ff`）が新しい矛盾を生まないかの確認。spike は不要と判断した
（round 2 の spike で記録に結果セルが入ることは確認済みで、revision 3 の主張はコードを読めば判定できる）。

## 結論（先に）

round 2 の M1・m1・m2・n1・n2 はすべて設計に入り、コードと合う。特に「数式もアンカーも無い位置は R3 で何もしない」は
`structural_deps`（`edit.rs:1630-1648`）の通りで、結果セルを含めて全エントリを写す新しい手順 2 は正しい。
新しい Blocker/Major は無い。**converged: yes**（Blocker 0 / Major 0 / Minor 1 / nit 1）。残る 2 件は C1 のタスク仕様で拾えばよい。

## 前ラウンドの解消状況

- M1（結果セルを落とす）: 解消。手順 2 が「位置ごとにすべて写す」に変わり、理由（`plan_strip` が結果範囲を `cells` に入れる、
  R3 は `structural_deps` でそれを覆うアンカーの結果範囲として strip する）も正しい。「数式もアンカーも無い位置は何もしない」は
  `structural_deps` の else 枝（`anchors_covering` が空なら何も push しない）と一致し、`structural_hit_cells` も空を返す。
  写像先は常にある（コピーの fresh run は `Run::fresh(…, MAX_ROWS)` / `MAX_COLS` で軸全体。`journal/sheets.rs:256`）。
  `read_range` のマスクは `pending_strips` → `plan_calc_strips` で同じ規則を通るので、保存前のマスクも同じ結果になる。
  固定ケース（`o1_arrays.xlsx` の `MyR*2`）と変異 `CopySkipsResultCells` が C1 に入った。
  付記: 写したエントリが cached exclusion とぶつかる心配（コピー先の継承マークが「cached」なら除外される）は無い。
  Journal はキャッシュを与える書き込みを拒否するので `cached` は常に空（`commit.rs:472-476` の `debug_assert!`）。
- m1（replay で後の記録を写す）: 解消。手順 1 が `calc_inputs_before(Some(seq))` を名指しし、`before` は排他的
  （`structural_inputs` の `seq >= end` で落とす。`commit.rs:485`）なので、コピー op 自身と後の op の記録は入らない。
  変異 `CopyMapsFutureStrips`（oracle 12 の `assert_eq!(live.calcs, twin.calcs)` で落ちる）も入った。ただし下の m1 を参照。
- m2（oracle 1 の順序と GUID）: 解消。Journal 側を先に append し、その op の `SheetLogged::Copy.guids` で逐次側を `Replay` で走らせる、
  と明記された。GUID の数が strip と無関係という根拠（`xr:uid` とスレッドの数で決まり、strip は `<v>` を消すだけ）も正しい。
- n1（`state_diff`）: 解消。C1 の触るファイルに `workbook/state_diff.rs` が入り、`guid_source` は比べずに両側 `Draw` を assert する、とある。
- n2（重複行）: 解消。

## Findings

### m1（Minor）: 写すエントリを `calc_inputs_before` 全体で取ると、call の後に失敗しうる読み取りが入る
- 根拠: 手順 1 は「`calc_inputs_before(Some(seq))` の `.structural`」を使い、op は「after the call」でそれを行う。
  `calc_inputs_before` は structural 以外に tracked/carried セル全部の現在状態を読み（`state_of`、`read_current_styles`。
  `commit.rs:417-430`）、そこで `Err` を返しうる。コピーは shadow を変えた後なので、ここでの `Err` は「Err ⇒ byte-identical」か
  poison の扱いを別に決める必要が出る。一方、必要なのは `.structural` だけで、それを作る `structural_inputs(&self, out, before)`
  （`commit.rs:482`）は失敗しない。また source の位置はコピーで動かないので、call の前に取っても同じ値になる。
  `add_chart_sheet` は chart の投影全体の入力として `calc_inputs_before` を使うので事情が違う。
- 修正案（C1 のタスク仕様で）: エントリは `structural_inputs(…, Some(seq))`（またはそれを包む失敗しない入口）で取る。
  取る時点は call の前でも後でもよいが、`Err` の経路を増やさないこと。変異 `CopyMapsFutureStrips` はそのまま有効。

### n1（nit）: §6.2 手順 1 に追記した行が長い
- 根拠: 「(`journal/sheets.rs`, mutant `ChartReadsFutureStrips`) (round 2 m1). Entries come from …」の行だけ折り返し幅を大きく超える。
  C1 の触るファイル一覧の行（`comments/threads.rs`, `workbook.rs`, `workbook/state_diff.rs`, tests). …）も同様。
- 修正案: Accepted にする編集のときに折り返す。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

m1 と n1 は revision を起こさず、C1 のタスク仕様（m1: 写すエントリは失敗しない `structural_inputs(…, Some(seq))` で取る）と
Accepted への編集（n1）で拾う。
