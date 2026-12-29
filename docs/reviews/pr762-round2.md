# PR #762 レビュー（Opus, round 2）

対象: test/journal-dt10-dt11 @ f00f0adcf58d230565bdec60253579157d919287

## 結論（先に）
round 1 の Major 2 件（M1、M2）は、挙動で確かめて解消していた。M2 は手で入れた変異が新しい行で落ちることを再現した。
Minor 4 件と nit 2 件も直っている。main との差分は今もテストファイル 6 つと review だけで、非テストコードは変わっていない。
main の取り込みで解いた衝突は `mod` 行 1 つだけで、両方の行を残している。新しい Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。F の種類に `note`（`AddNote`、comments と VML の part）と `table`（`AddTable`、table の part と関係）を足した。
  8 行が `part_ok: 1` を assert する。`part_ok` は `check_case` が「F で受理された part を書く barrier」を数えた値（history.rs の `part_ok`）。
  期待値は ADR-0024 oracle 11 に沿う。F は受理された part を書く op を 1 つ持ち、ノイズは F の触らない `A2` にあり、variant 1〜3 はバイト一致を求める。
  これは J1g の受け入れ（"oracle 11 … with oracle 4 and part-writing barrier ops in F"）を固定の行にしたものと読める。
- M2: 解消。`on_f_cell` の 4 行（variant 2、single と batch、ノイズは F の対象の `A1`/`B1`、slot 1 と 3）が `plan()` の
  `(2 | 4, Some(i)) => i` を通る。手で `=> n` に変えて `history::table::` を `--all-features` で回すと、`dt10_history_noise` が
  `dt10/v2/single_on_f_cell0/block0: P differs at xl/worksheets/sheet1.xml/cell/0,0` で落ちる。
  `the_rows_kill_the_r2_r4_and_c7_mutants` も落ちる。変異は元に戻した。
- m1: 解消。fixture は `(variant + fk/2)` の偶奇で決まる。variant 1〜3（refused の行は除く）では、block の 4 種類がどれも Oracle と Group の両方で回る（数え上げて確認）。
- m2: 解消。across の DT-11 行は、変異なしの `Counts` を丸ごと比べるようになった。`copy_no_inheritance` はノイズ cell を `A2` に移し、
  `copy: 1` とした。そのため `blocks_closed 1`、`copy_blocks 1`、`copies_ok 1` を固定している。kill も残る（下のテスト実行で通過）。
  `no_r2` は、構造 op を入れると kill が消えるので構造 op 無しのまま残した。コメントでそれを認め、epoch をまたぐ kill は
  `splice::mutant_r2_removed_is_killed_across_epochs` にあると書いている。round 1 の修正案のうち「コメントを実態に合わせる」に当たり、受け入れる。
  `p_only_byte_equal` を 0 にしてから比べるのは、DT-10 across 行（table.rs:92）と同じ扱いである。どちらの行もバイトを assert するので、何も隠さない。
- m3: 解消。`NoR2`（5 行）、`NoC7`（1 行）、`NoR4`（12 行）は、どれも落ちる行の名前を `assert_eq!` で厳密に比べている。
  `NoR4` のリストには `on_f_cell` の 4 行が全部入っている。この行も R4 を通る。
- m4: 解消。行の名前を `dt11/r1_skip_group_unreached` に変えた。doc の表とコメントは「到達を示さない、同値か到達不能かは未確認」と書いている。
- n1: 解消。doc のテスト名が実際の名前と一致した。
- n2: 解消。`git show --remerge-diff 029150a7` で見ると、手で解いたのは oracle1.rs の衝突だけで、`mod mutants;` と `mod dt79;` の両方を残している。
  ほかの hunk は無い。マージコミットのメッセージにも解き方が書いてある。

## Findings
なし。

## 確認したこと
- 非テストコード: `git diff --stat 850a5d87 f00f0adc` は history.rs、across.rs、oracle1.rs の `mod` 行 3 つと、新しい 3 ファイルと、review だけ。
  修正コミット（0355f2a4、cb161c61、366d4f88、f00f0adc）は 3 つのテストファイルにしか触れていない。
- 最終 head で `cargo test -p ooxml-xlsx --all-features --lib -- history::table:: history::across::table:: oracle1::mutants`
  （`tools/heavy.sh`、`CARGO_BUILD_JOBS=8`）を回し、5 本とも通った（6.0 秒）。
- M2 の変異の実行では、最初は cargo が変異前のバイナリを使い回して「通過」と出た。worktree が別でも target は共有で、編集の mtime が build より古かった。
  ファイルを touch して再ビルドし（`Compiling ooxml-xlsx` を確認）、上の失敗を得た。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
