# PR #215 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1f @ f5f1be075711753ec40682c9ceaaa95735232e27

## 結論（先に）
M1 は直った。`read_normalized` は先に `broken` を拒否し、`settle()` で stale・poisoned の shadow を replay してから読む。
panic 直後の読み取りは panic 前の値になり、読み取りを挟むかどうかで後の保存バイトは変わらない。
m1 の `generation` は、Journal の状態を変える入口（append、settle→recover、save、rebuild→replay）を全部通っていて、取りこぼしは見つからなかった。
Reload law の proptest（2 本）は 1000 ケースで緑。残りは Minor 2 件（テストの穴）。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`normalized.rs` の `read_normalized` が `broken` なら `Err(Broken)` を返し、`settle()?` してから読む。
  `a_read_after_a_panicked_write_is_the_pre_panic_read`（`NoSettle` mutant で落ちる）で確認した。
  エラーの形は `append`/`save` と同じ（`Broken`、replay が失敗すれば `Internal`）。
- m1: 解消。キーが `generation` になり、`the_calc_cache_does_not_survive_a_cut_log` は `OldCacheKey` mutant で落ちる。
- m2: 一部だけ解消。style-sensitive な fixture の proptest（`reload_law_on_a_style_sensitive_workbook`）と、
  recovery の前後で読む hook は入った。ただし「書き込みの間の読み取り」の hook は呼ばれていない（下の m1）。

## `generation` の網羅性（重点確認）
- 状態（`log`、`shadow`、`tracked`、`keys`、id ベクタ、`base`、`commit_mark`）を変える `&mut self` の入口は
  `append`、`settle`、`save`、`rebuild` だけ（`shadow_mut` は `#[cfg(test)]`）。
  - `append`: `settle()` の後、何かを変える前に +1。拒否（`Err(Op)`）や R1 skip でも +1 する（無効化が余分なだけで害はない）。
    barrier op（#199）も `append` を通るので同じ。
  - `settle` → `recover`（+1）→ `replay`（+1）。panic した append・save の後の最初の呼び出しがどれでも同じ経路を通る。
  - `save`: `settle()` の後、`save_inner` の前に +1。`Err` は `recover` で、panic は次の呼び出しの `settle` で、さらに +1。
  - `rebuild` → `replay`（+1）。
- 読み取りの最中に状態は変わらない（`state_of`・`would_strip`・`calc_inputs` は shadow を `&mut` で借りるが、意味のある変更はしない）。
  キャッシュは使う時点で `generation` と比べるので、書き込みより前に bump する現在の位置で足りる。
- 手書き変異: `append` の `self.generation += 1` を消すと `reload_law_and_replay_clause` が 64 ケースで落ちた（テストが bump を見ている）。
- プローブ（コミットしていない）:
  (a) oracle 1 の generator 300 ケースで、全 hook（op 後・settle 前・settle 後）で grid を読む drive と、読まない drive を同じ case で回した。
  最終の読み取りと save のバイトが一致し、キャッシュの generation が現在と同じときは `calc_inputs()` と一致した。
  (b) `sensitive_workbook()` に `num(A3)`・`formula(B4)` を入れ、`ApplyStep` 全 7 種の panic を `write_cells` に注入した。
  panic の直後と各 op の後に読むかどうかで、save 2 回分のバイトが一致した。`SaveStep` 全 7 種の save panic でも同じく一致した。
  settle を読み取りで行っても、次の append・save で行っても、`recover(mark, …)` は同じ mark で同じ replay をするので、副作用の差は出ない。

## Findings

### m1（Minor）: `Hooks::after_op` がどこからも呼ばれず、「書き込みの間の読み取り」が試されていない
- 根拠: `tests/normalized.rs` の `law_case` は `after_op: Some(read_after_op)` を設定するが、`oracle1.rs` の `drive` は
  `before_settle` と `after_settle` しか呼ばない（`grep -n after_op` で定義と設定の 2 か所だけ）。
  コミットメッセージの「m2: reads between writes」はテストとして存在しない。挙動は上のプローブ (a) で正しかった。
- 修正案: `drive` のループの末尾（受理・拒否のどちらの後も）で `tally.hooks.after_op` を呼ぶ。
  あわせて `read_before_settle` は、panic 前（`before` を取った時点）の grid とも比べる（今は settle 後どうしの比較で、
  pre-panic との一致は `drive` のバイト比較に頼っている）。

### m2（Minor）: `cache_is_fresh` が A1 の読み取りで必ずキャッシュを更新する前提に立っている
- 根拠: `refresh_inputs` は値を持つセルの読み取り（`strips`）でしか呼ばれない。A1 が空なら、古い generation のエントリが残ったまま
  `calc_inputs()` と比べることになる。プローブで save の後に `cache_is_fresh` を呼ぶと、Group fixture（A1 空）で偽の失敗になった
  （キャッシュは使われる時点で generation を比べるので、製品の挙動は正しい）。今のテストでは save の前にしか呼ばれないので表に出ない。
- 修正案: `cache_is_fresh` を「`calc_cache.generation == generation` のときだけ `calc_inputs()` と比べる」形にするか、値を持つセルを読む。

## 確認したこと
- `OOXML_J1_CASES=1000`: `reload_law_and_replay_clause` と `reload_law_on_a_style_sensitive_workbook`: 2 件とも ok（297 秒、`--test-threads 2`）
- 他の open PR: #216・#217・#218 も `journal/` に触る。#218（barrier ops part 2）の op は `append` を通るので bump の対象。
  J3 の `truncate` など、新しく Journal の状態を変える入口を足すときは `generation` の bump が要る（`mod.rs` のコメントのとおり）。
- CI: Rust のジョブはレビュー時点で pending。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
