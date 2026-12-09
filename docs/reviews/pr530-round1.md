# PR #530 レビュー（Opus, round 1）

対象: perf/xlsx-ej-second-session @ 361d0815c6f68fbc870ca28197a128ef6a5a55f4

## 結論（先に）
parked registry が古くなる経路は見つからなかった。全テストに「park を取り出すときに、新しく走査した registry と一致すること」の白箱アサーションを入れて回し、12 個の手書きプローブも足したが、どちらも落ちなかった。
truncate での破棄は意味のある変更だが、PR のテストではそれを外した変異が落ちない（m1）。もう 1 点、PR 本文で oracle の番号を取り違えている（m2）。
converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 検証したこと
- `cargo test -p ooxml-xlsx --all-features --lib`（既定の件数）: 995 passed。oracle 8（`tests::truncate`）、12、13（`tests::bisim`）、14（`tests::fast`）、
  U8b-2 の Rust 側テスト `inject_fault_fails_the_next_edit_and_undoes_it` を含む。
  U8 の Python テスト（`bindings/python/tests/test_transactions.py`）は CI の `Python binding (ubuntu-latest)` が緑。
  Python の rollback は `truncate` を通り、`truncate` の先頭で park を捨てる。
- **白箱の不変条件**: `shared_strings_active` で park を取り出すときに、`SharedStrings::activate` で新しく走査した結果と
  `lookup_dump` が一致することを `assert_eq!` で確かめる計装を入れた（コミットしていない）。
  これを入れた状態でも lib 全体の 1007 件が通った。生成ケースの oracle 1/11/12/13/14、splice、sheets、barrier を含む。
- **手書きプローブ（12 件）**: park を作るスキップがある場合と無い場合で、保存したバイトと拒否が一致するかを比べた。1 回目のセッションと、保存した後の 2 回目のセッションの両方で回した。対象の操作は次のとおり。
  splice（文字列を持つ行の挿入、文字列の行を削除してから文字列を書く）、`delete_rows`、`MergeClearing`、
  文字列セルへの数値の上書き、文字列と数値を混ぜた `write_cells`、拒否された `write_cells`、`delete_sheet`、
  fast truncate（park を持ったまま切る場合と、park を残して切る場合）、`rebuild`（replay）、
  R4 で消えた session item の文字列をもう一度書く場合。すべて一致した。
- **変異**:
  - drop instead of park: `second_session` の activation を数える 3 件が落ちる（PR の記載どおり）。
  - never drop on an applied op: `an_applied_op_drops_the_parked_registry` と、プローブ 2 件が落ちる（PR の記載どおり）。
  - park across truncate（`truncate` と `fast_exec` の破棄を外す）: PR のテストと既存の oracle 8/14 は**全部通る**。落ちたのはプローブだけ（m1）。
  - never invalidate on save（`save` の破棄を外す）: 全部通る。Q7 (A′) では保存のたびに shadow を開き直し（`commit.rs` の `open_shadow`）、
    park は捨てられるので、これは等価変異である（n1）。
- 構造操作の中の扱い: `grid.rs` は `t="s"` の数が変わるとき、`rebuild` で registry を初期化する前に有効化して park を消費する。
  splice の write step で park を残す場合は、structural step が適用済みなので、外側の `accept` が捨てる。
  barrier、構造操作、splice の拒否では park を残さない（`plain` の判定）。panic と `Internal` は `settle`/`recover` を経て replay に回るので、古い park は残らない。

## Findings
### m1（Minor）: truncate での park の破棄を、どのテストも固定していない
- 根拠: `truncate.rs` の 2 行（`truncate` と `fast_exec` の `parked_strings = None`）を消しても、`second_session`、`tests::truncate`、`tests::fast`、`tests::commit`、`tests::bisim` は全部通る。
  次の手順で古い park が使われる。
  1. `B4`（`t="s"`）に数値を書く（適用される）。
  2. `B1 = "x"` を書く（R1 でスキップされ、`B4` が数値のときの走査が park される）。
  3. `truncate(mark)` すると、fast path の `restore_cell` が `B4` を `t="s"` に戻す。registry が無いので refs は数えない。
  4. `C3` に文字列を書くと、古い park が取り出される。
  手順 4 の後に保存すると、test build では R4 の `the counted t="s" cells are the running refs` アサーションで panic する。release では `sst/@count` が 1 ずれる。
  挙動そのものは PR のコードで正しい。
- 修正案: `second_session.rs` に上の固定ケースを足し、出力が `C3` の書き込みだけをした Journal とバイト一致することを確かめる（oracle 8 の形）。

### m2（Minor）: PR 本文の「oracle 12」は oracle 11 のテストを指している
- 根拠: `history_independence_20k` と `history_across_structural_20k` は History independence（ADR-0024 Test oracle 11）である。
  oracle 12（Replay equality）のテストは次のもの:
  `tests::commit::{m1_a_second_session_write_back_keeps_the_first_output, replay_gives_the_bytes_of_the_live_shadow_before_and_after_a_save}`、
  `tests::structural::replay_equals_live_across_structural_ops`、`replay::tests::replay_rebuild_equals_live`、
  `tests::sheets::replay_reproduces_vectors_records_and_bytes`、`tests::oracle1` の生成ケースの replay 部分。
  これらは既定の件数で通った（計装を入れた状態でも通った）。
- 修正案: PR 本文の検証結果の欄を「oracle 11（…）」に直し、oracle 12 として上のテストを書く。

### n1（nit）: `save` の park の破棄は、(A′) では到達しても効かない
- 根拠: `save_inner` は shadow を `open_shadow` で作り直す。そのため、この行を消しても挙動は変わらない。
  C6（#516、shadow を残す）を入れたときに効く防御だが、R4 は `compact_sst` で registry を直接有効化して park を取らない。そのため #516 の下でも等価だと見ている。
- 修正案: コメントに「(A′) では冗長、C6 で shadow を残すときの防御」と書く。

## 他の open PR との干渉
#516（C6a、`commit.rs` の save と rebase）が同じファイルに触る。テキストの衝突はあり得るが、意味の上での衝突は n1 の範囲にとどまる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
