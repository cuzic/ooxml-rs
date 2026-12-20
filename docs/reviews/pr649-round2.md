# PR #649 レビュー（Opus, round 2）

対象: fix/xlsx-rename-column-calcchain @ a45ab9552392e9f8d0fbfb19eb6862f184fb15d0

## 結論（先に）
M1 は共有コード（`plan_cell_writes`）で根本から直った。恒等写像のときだけ `in_place` になり、formula set の集計と shared group の hand-off が普通の書き込みと同じ経路を通る。`table_rename.rs` の継ぎ当てと `pub(crate) chain` は消えた。
恒等写像を渡す呼び出し元は `rename_table_column` だけで、行・列の挿入削除は `plan_writes_after` を通らない。依存先は `!unshifted` のときは空のままなので、`invalidate` との二重集計も無い。
PR #648 とは衝突せず、合わせたツリーで `ooxml-xlsx` の全テストが通った。新しい穴は Minor が 1 件（hand-off の拒否が記録されていない）だけ。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`WriteIndexMap::is_identity` と `in_place`（`edit.rs` L1065）。プローブ: shared master の見出しを改名すると F1 に hand-off され、calcChain が消える（`a_shared_master_header_rename_hands_the_group_off`）。見出しが shared member（master は表の外の `D1`、`ref="D1:E1"`）のとき、`E1` は文字列になり、`D1` は master のまま残る。これは普通の書き込みと同じ。改名を 2 回する場合も、truncate の全切断点で一致した。
- m1: 解消。ADR note に記録され、`a_formula_header_rename_refuses_an_unremovable_calc_chain` で 2 回呼んでも byte-identical なことを確かめている。plan の時点で `check_remove_part` が拒否するので、エラーは round 1 の `RegistryRefused` ではなく `RemovePartRefused` になる。note の記述と合っている。
- m2: 解消。`j.shadow().calc_chain.is_some()` を確かめている。
- m3: 解消。note は §5 と R3 を根拠に書き直され、`p_calc_chain` では判定できないことも書いてある。`a_formula_header_rename_truncates` で 2 本の操作列を固定した。
- n1: 解消。n2: 解消（`chain` は private に戻った）。

## Findings

### m1（Minor）: hand-off による新しい拒否（`SharedFormulaMaster`）が記録されておらず、テストも無い
- 根拠: 見出し `E1` を縦の shared group の master（`<f t="shared" ref="E1:E2" si="0">"h"&amp;ROWS(A1:A1048576)</f>`、`E2` が member）にして `rename_table_column("Sales","h1","h3")` を呼ぶと、
  この PR では `Err(SharedFormulaMaster { cell: "E1", reason: "A1:A1048576 would leave the sheet" })` になる（main では `Ok` で、master の無い member が残る）。
  プローブでは、出力は byte-identical で、2 回目も同じ `Err` になった。Journal の append も `Err(Op(SharedFormulaMaster ..))` になり、save は Base と同じだった。
  挙動は §4.2 の hand-off の拒否（字句解析の失敗と範囲外だけ）と一致していて正しい。しかし ADR-0031 の note に書かれているのは `RemovePartRefused` だけで、AGENTS.md が求める拒否の記録と Err ⇒ byte-identical のテストが無い。
- 修正案: note の *New refusal* に 1 文足し、上の入力を `a_refused_formula_header_rename_changes_nothing` か新しいテストに加える。

### n1（nit）: `is_identity` の `Shift::Delete { count: 0 }` の腕は、到達する呼び出し元が無い
- 根拠: `grid.rs` L109 は `count == 0` を `InvalidStructuralBand` で拒否する。恒等写像を作るのは `table_rename.rs` の `Insert { at: 0, count: 0 }` だけ。害は無い（意味としては正しい）。
- 修正案: そのままでよい。

## 重点の確認
1. 判定の範囲: `git grep plan_writes_after WriteIndexMap` で、本番コードで `Some(WriteIndexMap)` を渡すのは `table_rename.rs` L208 だけ（ほかは `edit.rs` のテスト。`count: 1` 以上）。行の挿入・削除と PR #648 の行操作は `plan_writes_after` を通らないので、`in_place` に当たらない。`plan_handoff` の `staged = None` の経路は、以前と同じく `m.text` と package の part を読む。そのため、普通の書き込みの hand-off は変わらない。
   依存先: `d` は `!unshifted` のとき `DepSet::default()` のままなので、`invalidate` の strip と二重にならない。`plan_cell_writes` の後に必ず通る `plan_writes_after_clearing` が「別シートへの書き込み」を拒否するので、`staged` の文書が別シートの hand-off に使われることもない。
2. `RemovePartRefused`: 記録とテストがある（m1 は解消）。hand-off の拒否は上の m1。
3. Journal: 固定ケースとプローブ（shared master の見出しで `[h1→h3, h3→h4]`、`[A8, h1→h3, H1=SUM(Sales[h3]), h3→h1, A7]`、`[h1→h3, h2→h9]`、`[h2→h9, h1→h3]`）で oracle 1 が成り立ち、truncate の全切断点で、Journal を切った結果と新しく開いた Journal が同じ shadow・calcs・epoch・save になった。note の根拠（§5 の record、R3、`p_calc_chain` では判定できないこと）は正確。
4. PR #648: `git merge-tree` で衝突は無い（`edit.rs` の `Narrow` に `rows: None` が足されるだけ）。改名は `rows: None` の狭い rebuild を通り、R1 の行の移動とは交わらない。合わせたツリー（ローカルのマージ、push していない）で `cargo test -p ooxml-xlsx --all-features` の lib テスト（1381 件）と、出力が切れる前に見えた統合テスト 14 本が通った。

## 手書き変異
- X: `plan_handoff` の `master_text` を常に `m.text.clone()` にする（staged の文書を読まない）→ `a_shared_master_header_rename_hands_the_group_off` が落ちる（**殺された**）
- Z: hand-off の条件を `in_place` から `unshifted` に戻す → 同じテストが落ちる（**殺された**）

## CI（読んだだけ）
@ a45ab955 の時点では、`XLSX package types` と `xlsx-browser-changes` が成功していた。Rust の `test, clippy, codegen --check` を含むほかのジョブは実行中だった。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
