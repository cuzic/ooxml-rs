# PR #556 レビュー（Opus, round 1）

対象: test/xlsx-followups-batch1 @ 92bc0dc6

## 結論（先に）
変更は 6 ファイル、どれもテスト側か、挙動を変えない整理である。#513 m1 の「id で記録する」修正は、唯一の読み手 `p_dimension` と同じ写像（`Model::sheet_id`）を使う。
そのため、move の後でも読み手と書き手が一致する。新しい 2 つのテストは、それぞれの変異で正しい理由で落ちる。
ただし `Model::sheet_id` は move しか追わない。途中の位置の delete や add の後は、記録される値が Base の id にならない。
フィールドの doc と PR 本文は delete と add も扱えると書いているが、実際とは合わない（m1）。
converged: yes。

## 前ラウンドの解消状況
- #541 r1 m1: 解消。`set_hyperlink` から `forget_activation_on_error` を消す変異（手元で `let _ = was_active;` に置き換え）で、
  `a_refused_set_hyperlink_does_not_activate_the_registry` は `snapshot.rs:845`（`registries.strings.is_none()`）で落ちる。正しい理由で落ちている。
- #541 r1 n1: 解消。plan を 1 回作り、それを clone して `plan_cell_write` に渡し、元の plan を適用に使う。`plan_cell_write` は registry を変えない
  （`reserve` は `appends` に書くだけ）。そのため、clone した plan と以前の 2 回目の plan は同じである。拒否の経路は以前と同じで、
  apply より前の `?` だけを通る。したがって Err ⇒ byte-identical は保たれる。
- #513 r2 m1: move については解消（下記 m1 を除く）。`struct_sheet_ids` は `model.apply` の前に `model.sheet_id(op.sheet)` を記録する。
  読み手を全部当たった。
  - `rec.structural_sheets` を読むのは `predicates.rs:1107`（`p_dimension` の上限の検査）だけ。そこでの `i` は `out.stable_sheet(position)` で、同じ `Model::sheet_id` から来る。
  - `struct_log` のほかの使い方（`mod.rs` の replay と順序、`truncate.rs` の `steps_of`、oracle 1 の集計）は、`StructOp.sheet` を
    その時点の位置として正しく使っている。今回の変更は関係しない。
  - Rebase と Reopen の違い: `journal_side_record` はどの Journal に対しても Pair の記録を使う。これは以前の `struct_log` 由来の記録と同じ扱いである。
  - oracle 11（`history/across.rs:225`）は自前の記録を `j.sheet_index_of`（位置）で作る。oracle 11 はシート操作を生成しないので、位置と id は一致する（r2 と同じ判断）。変更はない。
  - 変異 `insert(op.sheet)`（位置で記録する）で、新しいテストは `by_id.rs:134`（`left: {0}, right: {1}`）で落ちる。正しい理由で落ちている。
- #539 r1 m1（見送り）: 理由は妥当。重みを 4 に上げても変異 A は落ちず、ストリームも動く。変異 A を落とすには専用のケース族が要る、という判断は r1 の修正案の前半と合っている。固定ケースが挙動を守っている。追跡先（Issue）は無い。
- #539 r1 n1（見送り）: 妥当。r1 でも「到達しない、記録だけ」としていた。
- #548 r2 nit: main で解消済み（`rebase.rs:1598` が「the rename に追従しない」と書いている）。
- #551 r2 n1: 解消（`strip_base` の doc が `A2` になった）。

## Findings
### m1（Minor）: 「id で記録する」は move にしか効かない。途中の delete と add の後は、記録が Base の id にならない
- 根拠: `Model::apply_sheet`（`model.rs:102`）は `Move` でしか `sheets` を変えない。Add については `next_fresh` を進めるだけである。
  手元のプローブ（コミットしない）で `sheets::book()`（Sa, Sb, Sc, Sd）を使って確かめた。
  - `del("Sb")` の後、Sd（位置 2、Base の id は 3）に構造操作をすると、`struct_sheet_ids = {2}` になる。
  - `add("Sn", 1)` の後、Sd（位置 4）に構造操作をすると、`{4}` になる。
  読み手の `p_dimension` も同じ写像を使うので、記録と検査の対応はずれない（このため Minor）。ただし、位置 2 の出力を Base の
  `sheet_position(2)`（Sc）と比べることになる。r2 の probe B（途中の delete）の形は、今もこの対応で検査されている。
  `struct_sheet_ids` の doc（「an earlier delete, move or add shifts positions」）と PR 本文は、delete と add も扱えると読める。
  生成器（oracle 1 の `SheetG`）は末尾への add と末尾の delete しか作らない。そのため生成ケースには影響しない。
- 修正案: doc を「move だけを追う。途中の delete と add は `Model` が追わない」に狭める。または follow-up で
  `Model::apply_sheet` に Delete と途中への Add を足す。その場合、`stable_sheet` と `sheet_position` も同時に正しくなる。

### n1（nit）: #539 m1 の見送りに追跡先が無い
- 根拠: PR 本文に「Killing mutant A ... needs a dedicated case family」とあるが、Issue は無い。
- 修正案: `[codex]` Issue を 1 つ立てる（専用のケース族: 依存のあるセルへの Iso だけの書き込み）。

## 実行（release、`--all-features`、手元、既定の件数）
- `cargo test -p ooxml-xlsx --lib journal`: 720 passed（うち 2 つは上のプローブ）、33 ignored。oracle 12（`rebase` / `commit` / `structural`）と oracle 13（`bisim`）を含む。
- 変異 2 つ（上記）はどちらも、狙ったテストで落ちた。プローブと変異は戻した。

## 他の PR との干渉
次の PR が同じファイルに触れている。どれも小さな差分なので、後から入る側が取り込みのときに確かめればよい。
- #507: `journal/tests/mod.rs`
- #491: `snapshot.rs`
- #276: `edit.rs`

## CI
レビュー時点（92bc0dc6）で、Rust のジョブ（test、clippy、codegen --check）は pending。ほかのジョブ（libreoffice、python ×2、Node、TS、3 つの read-back）は pass。マージ前に全緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
