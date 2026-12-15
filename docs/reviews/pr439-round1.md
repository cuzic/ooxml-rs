# PR #439 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3e-b @ af51b4967514ee73647311c7f078552f6317c497

## 結論（先に）
converged: yes。差分はテスト 5 ファイルと ADR-0024 だけで、製品コードの変更は無い。新しいテストは
作者の変異でも私の追加の変異でもすべて落ちる。ledger の 6 行を製品側の変異で確かめた。そのうち 1 行
（`KeepsEndsAboveT` の「synthetic」）の理由が J3d 以降は成り立たない。もう 1 つ、PR 本文の等価変異の主張の
片方が誤りだった。どちらも文書の誤りで、挙動に問題は無い（Minor 2、nit 2）。

## 前ラウンドの解消状況
- pr284-round2b m1: 解消。`cut_everywhere` はすべての `append` を `unwrap_or_else(panic)` し、`records_dropped` を返す。sheet ops で true、splice で false を assert している。
- pr285-round2 m1: 解消。`an_echo_record_keeps_the_api_of_its_call` が 4 つの api を、save、2 回目の save（引き継ぎ）、replay、書き直しのあとで確かめる。
- pr302-round2 の未検証点（panic・失敗・拒否・replay のあとの growth mark、fast と replay の両方が失敗する場合）: 解消（下の変異表）。

## 検証
- `cargo test -p ooxml-xlsx --all-features --lib journal`: 527 passed / 0 failed（21 ignored）。default features（`--lib journal`）: 496 passed / 0 failed（21 ignored）。
  （ブランチに `Cargo.lock` が無く、offline では解決できないので、メインの checkout の lock を untracked で使った）
- CI @ af51b496: Rust ジョブ（test/clippy/codegen）と Windows の Python は、レビュー時点で pending。ほかはすべて pass。
- 製品側の変異（手書き。各ビルドで指定したテストだけを回した）:

| 変異 | 結果 |
| --- | --- |
| `view.rs` の session record の `api: Api::Native` | `an_echo_record_keeps_the_api_of_its_call` が落ちる |
| 引き継ぎ record の api を `Native` に戻す（`.cloned().map(..)`） | 同じテストが落ちる |
| `grew_styles` を常に false にする（`mod.rs` の cfg(test) の一致 assert の後） | `the_growth_mark_survives_…` が落ちる（fast.rs:1423、growing cut が replay しない） |
| 同じく assert の前で false にする | 4 テストとも mod.rs:953 の内部 assert で落ちる（オラクルは製品側の自己検査） |
| 追加: `grew_styles \|\| has_style_plan`（過剰な mark） | `a_refused_call_leaves_no_growth_mark_on_the_next_call` が落ちる |
| `replay()` の `mem::replace(…, true)` と `rebuild()` の `broken = true` の両方 | `a_fast_path_and_a_replay_that_both_fail_…` が落ちる（fast.rs:1494） |
| 追加: `replay()` の set と `recover()` の `broken = true` の両方 | 既存の `replay_failure_breaks` が落ちる |
| 追加: `replay()` の set だけ | 既存の `a_panic_during_replay_leaves_the_journal_broken` が落ちる（m2） |
| ledger `BelowMark`: `check_truncate` の `seq < commit_mark` を外す | `below_the_commit_mark_is_refused_and_changes_nothing` が落ちる |
| ledger `KeepsEndsAboveT`: `echo_ends.retain` を消す | `a_cut_op_leaves_no_echo_end`、`the_fast_path_mutants_are_killed`、oracle14 の 2 件が落ちる（m1） |

- 残りの ledger の行（`FastRestoresOldestFirst`、`FastNoGrowthMark`、`Hook::OnlyCellXfsMark`、`OldCacheKey`、`RollsBackIdCounter`、
  `FastNoFallback`）: 名前の付いたテストは、自分の中で switch を入れ、変異なしで通ること・変異ありで落ちることを assert している
  （`kills`、`ledger::caught`、`(m, expected)` のループ）。all-features の実行で全部通った。
- J3a の 4 つの kill 検査を `ledger::caught` に替えた件: `caught` は `catch_unwind(..).is_err()` に、panic の場所が
  `journal/tests/` か `tests/common/` であることを加えたもの。厳しくなっただけで、弱くはなっていない。4 件とも通る。
- ADR §10.3 と §12 をコードと照合した。`truncate` は fast か replay で shadow を作り直してから返る。`check_truncate` の順は
  `TruncateBeforeCommit{seq,committed}`、`Broken{at: commit_mark}`（broken で `seq > commit_mark`）、`TruncatePastEnd{seq,last: current_seq()}`、
  `TruncateInsideCall{seq,call_end}`。ADR の文と合っている。note には日付があり、内容も正確。
- 他の PR との干渉: #336 が `journal/tests/mod.rs` に、#322 が ADR-0024 に触れる。どちらも行の追加なので、取り込みは機械的に済む。

## Findings

### m1（Minor）: `KeepsEndsAboveT` を synthetic とする理由が、J3d 以降は誤り
- 根拠: `tests/ledger_j3.rs:40` のコメント（「replay は `echo_ends` を作り直すので、`retain` を消す変異は等価」）と、
  `truncate.rs:31-35` の doc。fast path は replay しないので、`echo_ends` から cut を除くのは
  `truncate` の `self.echo_ends.retain(|_, by| *by <= seq)` だけになっている。この行を消すと 4 テストが落ちる（上の表）。
  つまり本物の変異で、`a_cut_op_leaves_no_echo_end`（値だけの cut なので fast を通る）がこれを殺す。
  switch は今も、replay の後に ends を戻す合成のものだが、ledger の説明と `synthetic: true` の理由が実態と合わない。
- 修正案: ledger のコメントと `TruncMutant::KeepsEndsAboveT` の doc を「replay の経路では等価。fast の経路では `retain` だけが ends を除き、
  その削除は `a_cut_op_leaves_no_echo_end` が殺す」に直す。`calcs.split_off` の「等価」も同じ前提に立っているので、あわせて見直す。

### m2（Minor）: PR 本文の「`replay()` と `rebuild()` の `broken = true` は互いに冗長」は半分だけ正しい
- 根拠: `rebuild()` の `broken = true`（replay.rs:204）と `recover()` の `broken = true`（:192）は、`replay()` の
  `mem::replace(&mut self.broken, true)` が Err でもそのまま残るので、それぞれ単独で消しても等価。一方 `replay()` の set を単独で外すと、
  既存の `a_panic_during_replay_leaves_the_journal_broken` が落ちる。panic は `rebuild` の Err の腕を通らないので、
  replay の途中で panic したとき broken を立てるのは `replay()` の set だけになる。「どの経路でも立たない」穴は見つからなかった。
  ただし、冗長なのは rebuild と recover の 2 行のほうで、`replay()` の set は冗長ではない。
- 修正案: PR 本文（と J3e-c の ledger の注記）を「rebuild と recover の `broken = true` は replay の set と等価。replay の set は panic の経路を担う」に直す。

### n1（nit）: `a_fast_path_and_a_replay_that_both_fail_…` の `if cut > j.commit_mark` はいつも真
- `cut = at + 1 > commit_mark` なので条件は要らない。無条件の assert にすると、将来この前提が崩れたときに空振りしない。

### n2（nit）: ledger は、名前の付いたテストがその変異を本当に入れているかを確かめない
- `every_j3_mutant_has_a_row_…` は `fn <test>(` があるかだけを見る。テスト本体に変異名が出てくるかも確かめれば
  （合成の行 `L2 op dropped` は除く）、行とテストの取り違えも検出できる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
