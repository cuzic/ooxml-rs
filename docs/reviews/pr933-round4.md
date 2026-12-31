# PR #933 レビュー（Opus, round 4）

対象: fix/xlsx-923-drop-emptied-rows-2 @ 1dabc915206a5fe66c35dd76c846703dca7fd342

## 結論（先に）
1dabc915 は `fast.rs` の 2 つのテストだけを作り直している。作り直したシナリオも、M2 の主旨（スナップショットが見た空の行は、replay のときと同じく、切り詰めの後も残る）を検査できている。
この PR で `delete_cols` が行を消すようになったため、高速な切り詰め（fast cut）で取り消す内容が変わる。その周辺をプローブで調べたが、fast cut と replay の差は見つからなかった。Blocker と Major は 0。converged: yes。

## 前ラウンドの解消状況
- round 3 の時点で指摘は残っていなかった。CI で落ちた `m2_a_row_a_snapshot_saw_stays` と `dt6_frozen_draws_kill_the_m1_and_m2_mutants` は、この head で通る（下の `journal::fast::` に含まれる）。

## (1) 作り直したシナリオは M2 を検査しているか
- `DropSeenRow` が効くのは `snapshot.rs` の復元で、条件は次の 3 つ: 切る側の操作が消すセルの行に source span が無い、子が無い、属性が `r` だけ。そのような行を、スナップショットが「行はあった」と見ていても消してしまうのが、この変異である。
- 以前のシナリオでは、残す側の `A8` 書き込みで行を作り、残す側の `delete_cols` でその行を空にしていた。#923 以降は、行が空になると `delete_cols` が行ごと消す。そのため変異に届かなくなっていた。
- 新しいシナリオは、残す側の `Hidden(false)` で属性が `r` だけの空の行 8 を作り、切る側の `B8` 書き込みがその行を見る。「残す側の操作が作った、セルの無いセッション行をスナップショットが見た」という M2 の前提はそのまま保たれている。`DropSeenRow` を入れると `ledger::caught` が落ちる（CI と手元の両方で）ので、到達していることも確かめられる。
- `frozen_m2` を、生成器の draw 201 から手で組んだものに置き換えた理由は、コメントに書かれている。M1 の frozen draw は変わっていない。

## (2) 行を消す `delete_cols` の前後での fast cut と replay
- 構造操作は `fast.eligible` が false である（`journal/mod.rs` の `one_cell_call`）。そのため、`delete_cols` を切る切り詰めは必ず replay になる。fast の経路に入るのは、`delete_cols` を残し、その後のセル書き込みだけを切る場合に限られる。
- 一時的なプローブ（コミットしていない）を `fast.rs` に足した。7 通りの手組みの操作列について、すべての切り詰め位置 `t` で `cut_and_save`（fast と replay の比較、保存したバイト列を含む）を実行した。また、すべての `k` × `near_end` × `save_at ∈ {None, 0, n/2}` で `oracle14_on` も実行した。
  - 残す側の `A8` → 残す側の `delete_cols(A)`（行 8 を消す）→ 切る側の `A8`
  - 他列のセルを伴う版、`B8` も書く版
  - `Hidden(false)` の行に対して `delete_cols` を 2 回
  - source にある素の行（`<row r='8'>`、`spans` 付きの `<row r='9'>`）を `delete_cols` が消し、その後の書き込みで行を作り直し、それを切る
  - 切る側の操作が作った行を、残す側の `delete_cols` が消す並び。truncate は末尾を切るので、「先に来て切られる操作」と「後に来て残る操作」は同時には成り立たない。この場合は、その操作列で取れるすべての `t` を走らせて確かめた。

  結果: 不一致は 0 件。oracle 14 の 162 回の切り詰めのうち 96 回が fast の経路を通った（replay への退避だけで済んだわけではない）。
- 手元で回したもの（縮小モード、`--test-threads=2`、`heavy.sh`、メモリ上限 6G）: `cargo test -p ooxml-xlsx-oracles --all-features --lib -- journal::fast:: journal::truncate::` で 67 件通過、7 件 ignored（2k の proptest）。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0。m1 は #934 で扱う）
