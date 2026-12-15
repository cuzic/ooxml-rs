# PR #514 レビュー（Opus, round 3）

対象: impl/0023-u4b2-journal-range-writes @ e06fd9654d6d5cc20e2b8fb26dc3997463a24829
（round 2 の head d242e267 / レビューコミット 38d85752 からの差分 = コミット e06fd965）

## 結論（先に）
ADR-0024 J1a (a) に合わせた設計の訂正は完了している。`CellWrite::FormulaWithResult`（FWR）は `Journal::write_changed_cells` の入口で、drop・`settle`・読み取りより前に `Unsupported { op: "with_result" }` になり、Journal は無変更（bytes・log 長・`next_seq`・keys・tracked・generation）。
`WriteValue` から FWR が消えたので、`groups: false` の `WriteCells`・splice・replay のどの経路でもキャッシュを供給する書き込みは作れない。`commit.rs` は main と同一で、`calc_inputs` の `debug_assert!`（`cached` は空）が戻った。
round 1 の M2/M3 は再現で解消を確認し、round 2 の M3 の 3 テストも通る。新しい Blocker/Major は見つからなかった。converged: yes。

## 前ラウンドの解消状況
- M1（FWR の後のスタイルだけの書き込みで R2 が書いた値を戻す）: 前提が消えた（FWR は Journal で `Unsupported`）。R2 の `new_cache`/`cache_written` 引数は削除済み。
- M2（FWR の後の入力書き込みで古いキャッシュが残る）: 同上。`write_supplies_cache` と `calc_inputs` の `cached` の FWR 対応は削除。`git diff origin/main -- crates/ooxml-xlsx/src/journal/commit.rs` は空。`cached.push` はテスト専用の `R3SubtractChanged` 変異の中だけ。
- M3（oracle 1 の 2 テストが落ちる）: 解消。`journal::tests::oracle1::`（`--all-features`）を 2 回流して 2 回とも全通過（`[dimension]` フレークも出なかった）。`oracle1_with_chart_sheets`、固定シードの `the_generator_hits_every_op_family_and_some_refusals`、`ledger::the_generated_cases_catch_r3_seed_mutants_and_never_r1_group` が通る。
- M4（oracle 1 の FWR 免除とチャートの許容の拡張）: 解消。`SideRecord` の `cache_written`/`cache_values`、`p_cache` の免除 4 か所と `cache/written` 節、`chart_output_allowance` の `written` 分岐がすべて消え、チャートの許容は PR #278 の owner 決定（Base のキャッシュだけ）に戻った。`oracle_strength`（18）・`sheets`（46）が通る。
- m1（ADR の古い Known edge）: 解消。U4b-2 note は FWR が `Unsupported` であることと、strip mask による `clear_range` の扱いを書いている。
- m2（同テキストの `set_formula` で書いたキャッシュが残る）: 前提が消えた。

## round 1 の修正が残っていることの確認（プローブ。コミットしない）
- round 1 M2（strip mask）: `clearing_over_a_pending_strip_does_not_read_the_stale_cache_m2` が通る。プローブで、`A1` を書いた後の `clear_range("B1:D1")` を DateTime/Duration の書き込みと組み合わせても sequential と一致（数・P・数式キャッシュ）。
- round 1 M3（DateTime/Duration はスタイル書き込み）: `a_date_write_is_a_style_write_for_a_style_dependent_formula_m3` が通る。プローブで、`CELL("format",…)` を 2 つ持つシートに、数値と日付を混ぜた 1 バッチ（`write_changed_cells` と `groups: false` の `write_cells` の両方）、日付 → 数値の書き戻しを流し、`Twin::finish`（P と数式キャッシュの比較）で一致。
- 双子のテストのキャッシュ比較（`formula_caches`）は残っている。

## FWR の拒否（プローブ。コミットしない）
`oracle_workbook` で、事前の編集なし／あり（`A1 = 5`、`C3 = 8`）の両方に対し、
(a) 全部 drop される書き込み（`A1 = 1`、`C3 = 7`）の間に Base と同じ FWR、(b) FWR が先頭で後ろに drop される書き込み、(c) 重複セル + FWR（sequential なら `Duplicate` になる入力）、(d) 不正な数式テキストの FWR、(e) 文字列結果の FWR、
をすべて `Unsupported { op: "with_result" }` で拒否し、`state_of_journal` と generation が不変。拒否の後の通常の `write_changed_cells` も sequential と一致した。

## 生成器のカバレッジ
固定シード 256 ケースで `GenOp::Groups` の値の種類を数えた（プローブ）: Number 33、Bool 33、Duration 27、Clear 26、DateTime 24、Iso 23、Str 22、Error 21、Formula 16、ClearValue 13、Remove 10。`GenOp::Block` は 4 種 × write/clear の 8 通りすべてで 9〜23。
`Groups` の重みは 4 のまま、FWR の重み 2 が他の種類に配られ、`Block` は 3 → 4 なので、U4b-2 の `groups: true` の書き込みと広げた `WriteValue` の種類のカバレッジは落ちていない。

## Open questions
- 1（P の等価 + キャッシュ比較を双子の基準にする）: 受理済み。
- 2（splice の DateTime/Duration がスタイル書き込みでない）: 主張どおり。`journal` モジュールは crate 内専用（`mod journal;`）で、`OpKind::Splice` を組み立てるのは `splice_input`（ログの `Op::Splice` の replay）とテストだけ。follow-up でよい。

## Findings

### m1（Minor）: 新しいテストの「全部 drop される書き込みと混ぜた」ケースが、実際には drop されない
- 根拠: `a_formula_with_a_result_is_unsupported_and_leaves_the_journal_unchanged` は全ケースの前に `num("A1", 5.0)` を流すので、3 番目のケースの `A1 = 1` は書かれる側になり、`B1`（共有文字列 "x"）への数値 2 も書かれる側。タスク仕様の「全部 drop される他のセルと混ぜたケース」を満たしていない。挙動は正しい（上のプローブ (a)、事前編集なしで確認。変換が `enter_range_write` より前なので順序上も drop に届かない）。
- 修正案: 事前編集なしで `[(A1, 1), FWR, (C3, 7)]` のケースを足す（follow-up でよい）。

### n1（nit）: `range_writes::write_value` の `_ =>` が FWR 以外の将来の変種も `with_result` で拒否する
- 根拠: `CellWrite` は `#[non_exhaustive]` だが同じ crate なので網羅 match が書ける。`_ =>` だと新しい変種を足したときにコンパイルが通り、誤った `op` 名の `Unsupported` になる。
- 修正案: `CellWrite::FormulaWithResult(..) =>` と明示する。

### n2（nit）: 既定の feature での test ビルドに unused import の警告
- 根拠: `journal/tests/normalized.rs:16` の `use crate::journal::op::WriteValue;` の使用が `#[cfg(feature = "fault-injection")]` の関数だけにあり、`cargo test -p ooxml-xlsx --lib`（`--all-features` なし）で警告が出る。CI のゲート（`--all-features`、clippy `-D warnings`）は通る（clippy をこの head で確認）。round 1 の head から存在。
- 修正案: 関数内の `use` に移すか、同じ cfg を付ける。

## 実行したもの
- `cargo test -p ooxml-xlsx --lib journal::tests::range_writes`: 25 通過（PR の 23 + プローブ 2）。
- `--all-features journal::tests::oracle1::` × 2: 全通過（プローブ 1 を含む 32）。
- `--all-features` の `ledger::the_generated_cases_catch_r3_seed_mutants`、`oracle_strength`、`sheets`、`commit`、`truncate`、`normalized`: 全通過。
- `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings`: 警告なし。
- 他の open PR: #491（`journal/commit.rs`・`journal/mod.rs`）、#513（`tests/predicates.rs`・`tests/sheets.rs`）、#507（`tests/mod.rs`）とファイルが重なる。`commit.rs` は main と同一に戻ったので #491 との衝突面は round 2 より小さい。意味上の干渉は見当たらない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
