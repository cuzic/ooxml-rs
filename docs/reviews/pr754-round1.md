# PR #754 レビュー（Opus, round 1）

対象: test/journal-dt5-dt6 @ 7ffd1ee73c6ef8ddf338854ead747ba3d0659af4

## 結論（先に）
DT-5 と DT-6 の期待値は ADR-0024 §10.3（と §5.1、§10.1）から導けて、出力を凍結しただけの行はない。
凍結した M1・M2 の行は、変異なしで通り、変異ありで落ちる（再実行で確認した）。主張された変異の kill 表は
再実行で一致し、手書きの 4 変異もすべて表で落ちた。`oracle8_on` の切り出しで既存の oracle8 のテストは通る。
Blocker と Major はない。converged: yes。表の行が空振りしても気づけない点（m1）は follow-up でよい。

## 前ラウンドの解消状況
round 1 なので無し。

## 検証したこと
- `tools/heavy.sh cargo test -p ooxml-xlsx --lib --all-features -- dt5_ dt6_ oracle8_generators oracle14_generators oracle14_kills truncate_equals --nocapture`:
  12 本すべて通った。既存の `truncate_equals_never_having_had_the_ops*`、`oracle8_generators_reach_every_kind_of_cut`
  （cut 203, kept_all 49, saved_before 67, structural 135, below_mark 43, skipped 5）、`oracle14_*` は、`oracle8_on` の切り出し後も通る。
- 変異の kill 表（`--nocapture` の出力）は PR 本文と一致する:
  - DT-5: `BelowMark`（truncate.rs の `assert_matches!` で落ちる）、`KeepsEndsAboveT`（`observe` の比較）、
    `RollsBackIdCounter`（ids の比較）、ほかに `FastKeepsKeys`、`FastKeepsEnds`、`FastSkipsOneRestore`、`FastSkipsReapply`、
    `FastKeepsTracked`、`FastTakesIneligible` が落ちる。`FastNoGenerationBump` と `FastRestoresOldestFirst` は生き残る（DT-6 が落とす）。
  - DT-6: 列挙した 8 つの変異がすべて落ちる。凍結した M1（`FastRestoresOldestFirst`）と M2（`Hook::DropSeenRow`）は、
    `dt6_frozen_draws_kill_the_m1_and_m2_mutants` で「変異なしで通る」と「変異ありで落ちる」の両方を assert している。
- どちらの表も落とさない `TruncMutant`: `FastNoGrowthMark`、`ForceKeptStyleGrowth`、`FastNoFallback`。
  PR で skip する 3 本も、もともとこれらを落としていない（`oracle14_kills_the_m1_and_m2_mutants` は M1・M2 だけ、残り 2 本は分布の確認）。
  これらを落とすのは既存の固定テスト（`the_fast_path_mutants_are_killed` など）で、skip の対象ではない。したがって kill 力は減らない。
- 手書きの変異（`journal/truncate.rs` を一時的に書き換え、コミットしていない）:
  | 変異 | 落ちたテスト |
  |---|---|
  | `echo_ends.retain` を消す | `dt5_truncate_cuts`、`dt6_fast_truncate_paths`（`keyed/number_over_kept`: ends が残る） |
  | `fast_plan` で、再適用する kept op の適格性の確認を消す | `dt6_fast_truncate_paths`（`replay/kept_write_cells_reapplied` が FAST になる。oracle 14 の比較は通るので、§10.3 から導いた経路の期待値だけがこの変異を落とす） |
  | `only_cut = tr.since > t` を `>=` にする | `dt5_truncate_cuts`、`dt6_fast_truncate_paths` |
  | `check_truncate` で、`seq == commit_mark`（>0）も拒否する | `dt5_truncate_cuts`、`dt6_fast_truncate_paths`（`keyed/cut_to_the_mark`）、`dt6_a_cut_bumps_the_generation` |
- 行の空振り: 一時的なプローブで DT-6 の全 26 行の `Counts` を出した。refused でない 24 行はすべて
  `cut: 1, immediate_saves: 1` で、FAST の 13 行はすべて `immediate_fast_saves: 1`。refused の 2 行は `refused: 1`。
  いまは空振りしている行はない（ただし m1）。
- 期待値の根拠: FAST は §10.3「every cut op is a keyed op」、REPLAYED は §10.3 の fallback の列挙
  （structural、barrier、row/col property、複数ターゲットの call、shared-group・array cell、再適用する op が不適格）、
  `keyed/cut_after_kept_structural` は round 7 M4、REFUSED は §10.3 の `TruncateBeforeCommit`。DT-5 の id counter は §10.3
  「The id counter is not rolled back」と §5.1。どれも ADR の文から導け、出力の凍結ではない。

## Findings

### m1（Minor）: DT-6 は cut が起きたことと、保存バイトを比べたことを assert していない
- 根拠: `fast.rs` の `path(c)` は `(fast.min(1), replayed.min(1), refused)` だけを見る。`oracle14_on` は
  両側の保存が同じ `Err` なら `compare_saved_bytes` で `Ok(false)`、最後の保存も `(Err(_), Err(_)) => {}` で通る。
  skip される `oracle14_generators_take_the_fast_path_often_enough` は `immediate_saves >= 200` と
  `immediate_fast_saves >= 25` で、バイト比較が実際に行われることを保証していた。DT-6 には、この保証がない。
  プローブではいま全行が `cut: 1, immediate_saves: 1` なので、挙動は正しい。
- 修正案: refused でない行で `c.cut == 1 && c.immediate_saves == 1`、FAST の行で `c.immediate_fast_saves == 1` も assert する。

### n1（nit）: `oracle8_on` に移したことで、`steps_of`（`drive`）が `StateGuids` の外で走る
- 根拠: 元の `oracle8` は `_twins` を `steps_of` より前に取っていた。いまは `oracle8_on` の中で取る。
  `drive` は GUID の決まり方に依存しない（oracle1 のテストも `StateGuids` なしで回る）。`oracle14` も同じ順序なので、挙動の差はない。
- 修正案: 不要。気になるなら `oracle8` 側でも `_twins` を取る。

### n2（nit）: `dt6_generation_bumps` の根拠とコメント
- 根拠: generation の bump は §10.3 には書かれておらず、ADR-0024 の実装ノート（「`generation` needs no extra bump: every append and every replay already bumps it」）からの推論である。
  コメントは「a replay rebuilds (and bumps) more than once」だが、assert は `>` だけ。
- 修正案: コメントを assert に合わせる（「at least once」）。

### 参考（finding ではない）
- 手書き変異の受け入れ条件（#739）は、PR では既存の `TruncMutant` で代用している。上の 4 つの手書き変異で、条件は満たしたことにする。
- #748 はマージ済み。マージの前に base を main に付け替えること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
