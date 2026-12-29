# PR #762 レビュー（Opus, round 1）

対象: test/journal-dt10-dt11 @ 6f0d2358b2122baf9f07de2ff90170aed4f96cb4

## 結論（先に）
差分はテストだけで、`mod` 宣言 3 行のほかに非テストコードと既存テストの変更は無い。
DT-11 の凍結 kill は、手で試した 3 つ（`ChainKept`、`NoR2`、`CopyNoInheritance`）がどれも本物だった。
ただし DT-10 の 20 行は、置き換える reach テストが固定していた経路のうち 2 つを通らない。
part を書く F の op と、variant 2 の「F が後で書くセルへのノイズ」である。PR では行が生成器の代わりになるので、
この 2 つを行で失うのは Major とした。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: DT-10 の行に part を書く F の op が 1 つも無い（全 20 行で `part_ok: 0`）
- 根拠: `history/table.rs` の `f_of` が作る F は single、batch、row、barrier(Zoom, kind 17)、refused の 5 種で、
  どれも part を書かない。期待値も全行 `part_ok: 0` に固定されている。置き換え元の
  `the_generator_exercises_noise_round_trips_and_every_variant`（PR では skip）は
  `st.part_ok > 20`（"part-writing ops reach F"）を assert していた。
  part を書く op（sparkline、note、thread、image、table）とノイズの組み合わせで oracle 11/4 を見る決定的な行が、PR では無くなる。
  module doc の置き換え範囲（"every variant has noise, round trips, refused F ops and row/barrier ops"）も、この軸を黙って落としている。
- 修正案: F の種類に part を書く barrier を 1 つ足す（例: note か table。`part_ok: 1` を assert）。
  variant との組み合わせは pairwise でよい（行は 20 から 24 程度に増える）。

### M2（Major）: variant 2 の本体（F が後で書くセルへのノイズを、F の最初の op より前に置く）を、どの行も通らない
- 根拠: ADR-0024 Test oracle 11 は variant 2 を "noise also on cells F writes later (before F's first op there), plus a
  different value written before each of F's full content ops" と定めている。行のノイズはいつも pool の 4 番
  （`A2` か `D3`）で、doc にもあるとおり F はそこに触れない。このため `plan()` の `(2 | 4, Some(i)) => i`
  （ブロックを F の最初の op より前に限る分岐）に行が入らない。variant 2 の行で効いているのは pre-write（`pre`）だけになる。
  同じ cell で「ノイズの書き戻し → F の書き込み」が残骸を残す種類のバグは、PR では縮小した proptest に頼るしかない。
- 修正案: variant 2 の行のうち 1〜2 行（single と batch）のノイズ cell を F の対象（pool の 0 番 `A1`）にする。
  `noise_ops` の期待値と、ブロックが F の op より前に入ることを assert する。variant 4 も 1 行、F が触れる excluded cell にするとよい。

### m1（Minor）: DT-10 で block の種類と fixture が完全に連動している
- 根拠: `kind = (v+fk) % 4` で、fixture は `(v+fk)` の偶奇で選ぶ（強制で Group になる行を除く）。そのため kind 1（patch と書き戻し）と
  kind 3（Base index）は Group だけ、kind 0 と 2 は Oracle だけ（v4 と refused の行を除く）で回る。
  doc の「どの variant とも、どの F 種類とも組む」は正しいが、fixture との pairwise は成り立たない。
  `NoR2` が 2 行（どちらも Oracle の block0）でしか落ちないのも、これと関係しているとみられる。
- 修正案: fixture を `(variant + fk / 2)` などで替え、kind と偶奇がずれるようにする。

### m2（Minor）: across の DT-11 行が、名前やコメントの主張どおりのものを通っていない
- 根拠: プローブで `check` の `Counts` を出した。
  - `dt11x/copy_no_inheritance`: `blocks_closed: 0, copy_blocks: 0`。ノイズブロックが 1 つも置かれていない。
    コメントの「a noise block was placed」と doc の「L's noise on the copy」は事実と違う（kill 自体は本物で、確認済み）。
  - `dt11x/no_r2`: `structural_ok: 0, epoch_ops_ok: 0`。縮小で構造 op が消え、epoch をまたがない普通の NoR2 kill になった。
    これは `history::mutant_r2_removed_is_killed` と同じ種類で、「across structural ops」を凍結したものではない。
    ただし epoch をまたぐ kill は `splice::mutant_r2_removed_is_killed_across_epochs`（skip されない）に残るので、検出力は失われていない。
- 修正案: 行で `blocks_closed + blocks_spanning + copy_blocks >= 1` を assert する（または期待する `Counts` を丸ごと比べる）。
  コメントを実態に合わせるか、構造 op とノイズが残るように縮小し直す。

### m3（Minor）: `NoR4` の assert が PR 本文の主張より弱い
- 根拠: `the_rows_kill_the_r2_r4_and_c7_mutants` は `r4 >= 1` しか見ていない。プローブでは 7 行が落ち、本文の記載と一致した。
  行を減らして 1 行しか落ちなくなっても、このテストは通る。
- 修正案: `NoR2` や `NoC7` と同じく、落ちる行の名前のリスト（7 行）を `assert_eq!` で比べる。

### m4（Minor）: `dt11/r1_skip_group` は何も確かめていない
- 根拠: PR 自身が書くとおり、この行は mutant に到達しない（`node_same` は shared member で成り立たない）。
  到達しない mutant が「殺されない」のは当然なので、この行は同値性について何も示さない。
  doc コメントは正直に書いており、誤解を招くほどではない。それでも「DT-11 は 8 mutant＋殺されない行」という表の数え方は、実態より強く見える。
  到達するかどうかは `ledger::mutant_r1_skip_group_is_equivalent_in_j1` も示していない（候補の op が R1 (c) を満たすかは未確認）。
- 修正案: 行を残すなら名前を `r1_skip_group_unreached` などに変え、到達は未確認と表に書く。
  または、到達を数える test-only のカウンタで到達を assert する（follow-up でよい）。

### n1（nit）: doc コメントのテスト名が実際と違う
- `history/table.rs` の module doc は `the_rows_kill_the_r2_r4_c7_dimension_mutants` と書くが、
  実際の名前は `the_rows_kill_the_r2_r4_and_c7_mutants` で、dimension も殺さない。

### n2（nit）: #758 と `oracle1.rs` の同じ行で衝突する
- 両方とも `mod table;` の直後に `mod` を足している（#758 は `mod dt79;`）。後からマージする側で、行の衝突を 1 つ解くことになる。

## 確認したこと
- 非テストコードと既存テスト: 差分は新しい 3 ファイルと `mod` 宣言 3 行だけ。
- ADR との整合: variant 1〜3 はバイト一致、variant 4 は P だけ（oracle 11 "a fourth variant compared in P only"）。
  epoch をまたぐブロックは P だけ（§7.1 の History independence "Across a structural op the output is equal in P"）。
  ブロックの 4 種類は oracle 11 の Blocks と一致する。期待値は ADR から導ける。
- `mutant_dimension_by_restored_cell_is_killed`（history.rs:951）は、固定の `item_ops` を `kills` に渡す手書きのテストで、
  生成器も reach の数え上げも使っていない。Issue #739 の skip 対象（reach・coverage・`generated_*`）には当たらない。
- 手で試した kill（非テストコードの mutant 経路を env で無効にし、新しい 5 本だけを `--all-features` で回した。元に戻し済み）:
  - `ChainKept`（commit.rs の `skip_chain`）を無効にすると、`dt11/chain_kept` が「survives」で落ちる。
  - `NoR2`（mod.rs の `no_r2`）を無効にすると、`dt11x/no_r2` と `the_rows_kill_the_r2_r4_and_c7_mutants`（NoR2 の 2 行）が落ちる。
  - `CopyNoInheritance`（copy.rs の `no_inherit`）を無効にすると、`dt11x/copy_no_inheritance` が「survives」で落ちる。
  - 無効にしない状態では 5 本とも通った（3.4 秒）。`NoR4` で落ちる DT-10 の行は 7 行だった。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 2）
