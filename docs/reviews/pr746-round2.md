# PR #746 レビュー（Opus, round 2）

対象: impl/opx-style-sheet-writes @ 384152608ba598f63fdd623608bef95b75c35bb9

## 結論（先に）
M1 は直った。複数 op の呼び出しは範囲（最初の seq → 最後の seq）を記録し、その内側への `truncate` は検査段階で `TruncateInsideCall` になって何も変えない。
呼び出しの終わりとコミットマークへの `truncate` は受け付ける。replay・fast path・commit のどれでも、記録はほかの状態と食い違わない。
main の取り込み（38415260）で失われたメソッドやスタブは無い。
残りは Minor 2 件と nit 2 件: 呼び出しの途中の panic で一括が半分残ること、`truncate` が記録を消す処理を落とす変異でもテストが落ちないこと。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- M1: 解消（2b2f2f79）。`call_end` が `calls`（`BTreeMap<first, last>`）を引く。`check_truncate` は `TruncateBeforeCommit` → `Broken` → `PastEnd` → `InsideCall` の順に、状態を変える前に判定する。
  公開 API のテスト `truncate_inside_a_style_batch_is_refused` は、拒否された切断の後も双子と `to_bytes()` が一致することを確かめている。
  ledger の NOT_APPLICABLE は空になり、ADR-0024 に post-acceptance note もある。
- m1: 解消。`cells_arg` は展開の前に `ReadOptions::default().max_cells` を超える範囲を `RangeTooLarge` にする（Python テストあり）。
- m2: 解消。Rust（`a_refused_batch_after_uncommitted_ops_matches_a_journal_that_never_saw_it`）と Python（`test_refusal_inside_rust_after_uncommitted_ops`）に、未コミットの op がある状態で一括が拒否される経路のテストがある。
- m3: PR 本文の Open questions に記録された（`height=None` は新しい `RowCall` ができるまで互換層が UnsupportedFeatureError を出す）。これで足りる。
- n1: 解消（`CellCall` を 1 つ受け取って clone する）。n2: コメントで説明されている。n3: `.pyi` のコメントに書かれた。n4: main の取り込みで解消。

## 確認した点（指摘なし）
- **commit**: コミットは呼び出しの外でしか起きないので、コミットマークをまたぐ記録はできない。マークより下の記録は `call_end` の範囲判定（`commit_mark..=current_seq`）で無視され、
  マークちょうどで終わる記録は `Some(mark)` を返す。`a_multi_op_call_below_the_commit_mark_is_settled` がこれを見ている。
- **replay / fast path / recover**: 記録は seq だけを持ち、replay は op を元の seq のまま再適用するので、記録が古くなることはない。
  `recover` が巻き戻すのは、記録の外にある現在の 1 op だけ。
- **拒否された一括**: `multi_op_call` は失敗すると `end_call` を呼ばずに `truncate(entry)` する。`entry` は前の呼び出しの終わりかコミットマークなので境界で、記録は残らない。
- **Err ⇒ byte-identical**: `check_truncate` の前に状態を変えるのは `replay_guids = None` と `settle()` だけで、どちらも以前からある処理。内部テストは `frozen` で、公開テストは双子との `to_bytes()` 比較で、無変更を確かめている。
- **truncate の後**: `calls.split_off(seq + 1)` は、切断点より後に始まる記録を消す。切断点が記録の内側に来ることは拒否されるので、半分だけ残る記録は無い。
- **マージ 38415260**: `git show --remerge-diff` で見た。`workbook.rs` は、こちらの G-W1..G-W4 と main の G-R1 `cell_styles` を両方残し、`unfreeze_panes` の閉じ括弧も戻している。
  `_native.pyi` も両方のブロックを残している。親 2 つの `fn` 名と `def` 名の和集合は、マージ結果にすべてある（`workbook.rs` は 60/49 → 61、`.pyi` は 82/71 → 83）。

## Findings

### m1（Minor）: 一括の途中で panic すると、それまでのセルの op が残る（呼び出しとして取り消されない）
- 根拠: panic で残る stale マークは、`append`（`mod.rs` L515–524）が op ごとに置くもの。
  `multi_op_call`（`public.rs` L558–568）には unwind への備えが無い。k 個目の `append` で panic すると、次の呼び出しの `settle()` が取り消すのは k 個目だけになる。
  `entry+1..k-1` の op は残り、記録も無い（`end_call` に届かないため）。一括の一部だけが適用された状態になり、公開 doc の「all or none」と ADR-0024 §9.3 の「panic した呼び出しは次の呼び出しで取り消される」に、複数 op の呼び出しでは合わない。
  発生には内部の panic（バグ）が要り、残る状態は op ごとには整っている。このため、ADR-0024 の panic 経路の前例（round 7 m4）に合わせて Minor とする。Python では `PanicException` を捕まえて続けられる。
- 修正案: `begin_call` で `open_call: Option<u64>`（entry）を立て、`end_call` と、失敗時に `truncate` するときに下ろす。`settle()` は `open_call` が立っていれば `truncate(entry)` 相当まで戻す。
  fault injection の panic で、一括の 2 セル目で panic したときに双子と一致するテストを足す。

### m2（Minor）: `truncate` が記録を消す処理（`calls.split_off`）を落とす変異をテストが捕まえない
- 根拠: `truncate.rs` L179 の `drop(self.calls.split_off(&(seq + 1)));` を消した変異で、`journal::tests::truncate` と `ledger_j3` の 18 件はすべて通った。
  `truncate_inside_a_multi_op_call_is_refused` の `call_end(2) == None` は、`current_seq` = 1 の範囲判定で `None` になるので、記録を消したかどうかを見ていない。
  変異のもとでは古い記録 `{2: 4}` が残る。プローブ（一括 B1..B3 → `truncate(1)` → C1, C2 を put → `truncate(2)`）は、正しい挙動では `Ok` だが、変異では `TruncateInsideCall` になって落ちた。
  拒否しすぎの方向だが、AGENTS.md の「新しいコードには、それを壊す変異を用意し、テストで落ちることを確かめる」を満たしていない。
- 修正案: 上のプローブ（切断の後に seq を再び使い、記録があった位置で `truncate` が通ること）をテストに足す。

### n1（nit）: コミットで `calls` を空にしていない
- 根拠: `commit.rs` は `calcs` などをコミットで空にするが、`calls` は空にしない。挙動は正しい（マークより下の記録は無視される）が、一括 1 回ごとに 1 件ずつ増え続ける。
- 修正案: `commit_mark` を更新するところで `self.calls.clear()` する。

### n2（nit）: `journal_sheet_writes.rs` の新しいテストが `assert!(matches!(..))` を使っている
- 修正案: AGENTS.md の表に従い `std::assert_matches!` にする（内部テストはすでにそうしている）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
