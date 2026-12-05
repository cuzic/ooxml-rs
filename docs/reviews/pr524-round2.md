# PR #524 レビュー（Opus, round 2）

対象: impl/0023-u8b2-python-transactions @ 7a96993ec402d4a72b23725ebb6661f724107a64
（round 1 の head ee005975、レビューコミット 1cf85c85 からの差分 7a96993e を確認）

## 結論（先に）

M1 は挙動で解消した。`handles::end` の rollback が panic しても owner を消して `notify_all` し、guard を持ったまま
再 panic するので mutex は poison し、**その時点で待っていたスレッドも後から来た呼び出しも** `PoisonedError`
（`("binding","HandlePoisoned")`）で返る。永久に待つスレッドは無い。rollback が終わっていないので handle を
行き止まりにするのは ADR-0023 §11.2（「a rollback that failed leaves `HandlePoisoned`」）と整合する。m1・m2・n1 も解消。
hook は通常の wheel に出ていない。新しい指摘はテストの穴（m3、Minor）と n2（nit）で、converged: yes。

## 前ラウンドの解消状況

- M1: 解消。round 1 の再現（worker の `__exit__` で rollback が panic → 別スレッドと main の `read_cell`）は、
  hang せずに worker が `PanicException`（`__context__` は元の `KeyError`）、他は `PoisonedError` になった。
- m1: 解消。rollback `Err` で `__exit__` は `InvalidInputError`（注入した `InvalidStructuralBand`）を送出し、
  `__cause__` が元の `KeyError`。待っていたスレッドは再開し、以後の編集と新しいトランザクションも通る。
- m2: 解消（`Workbook.transaction` の docstring と ADR note に「owner は OS スレッド、ブロック内で `await` しない」）。
- n1: 解消（`recovered == Some(me)` のときだけ消す）。

## M1 の意味の判断（§11.2）

- 待っているスレッド: `notify_all` は guard を持ったまま出し、guard の drop は poison を立ててから unlock するので、
  起きたスレッドは必ず「owner 無し・poison あり」を見て `Acquired::Dead` → `HandlePoisoned` になる（lost wakeup も
  「poison 前の状態を見る」窓も無い）。プローブ p1: worker のトランザクション中に 3 スレッドを `read_cell` で待たせてから
  rollback を panic させる → 3 スレッドとも `PoisonedError` で戻った。
- 新しい呼び出し: main の `read_cell`・`write_cells`・`to_bytes`・`transaction().__enter__()` はすべて
  `PoisonedError`（kind `HandlePoisoned`）。待たない。
- rollback の `Err`（m1）: owner は消え、poison は立たない。handle は使えるが、ロールバックされなかったブロックの
  編集は残る（プローブ p3 で A2 が残ることを確認）。これは round 1 で読んで正しいとした `truncate` の `Err` の意味
  （例外は送出される）どおりで、新しい問題ではない。
- `recover` の共通化: `recover` は `roll_back` を `catch_unwind` 内で呼ぶだけの変更で、round 1 で確認した
  トランザクション内 panic の経路は変わっていない（`test_a_panic_inside_a_transaction_*`、
  `test_waiting_threads_resume_after_the_owner_panics_and_recovers` は緑）。hook で `recover` の rollback も panic させた
  プローブ p2（トランザクション内の `__inject_fault("Target", True)` + `__inject_rollback_fault(True)`、別スレッドが待機）でも、
  worker は「the rollback panicked too」の `PanicException`、待機スレッドと main は `PoisonedError` になった。
- hook の漏れ: field・`inject_rollback_fault`・`roll_back` 内の分岐・`__inject_rollback_fault` はすべて
  `cfg(feature = "fault-injection")`。release wheel では `hasattr(wb, "__inject_rollback_fault")` は `False`
  （fault-injection wheel では `True`）。`fault-injection` は default feature ではない。

## Findings

### m3（Minor）: 「その時点で待っているスレッド」を起こす経路にテストが無い（変異が生き残る）

- 根拠: `test_a_panicking_rollback_in_exit_releases_the_owner_and_poisons_the_handle` は worker の終了を待ってから
  別スレッドを起動するので、rollback panic の時点で condvar で待っているスレッドがいない。手書きの変異
  `if rolled.is_ok() { handle.condvar.notify_all(); }`（panic の枝だけ通知しない）で fault-injection wheel を作ると、
  `-m fault_injection` は 14 passed のまま。同じ wheel でプローブ p1（待機中のスレッドがいる形）は「waiter hung」で落ちる。
  挙動は正しい（現コードは全経路で通知する）ので Minor。
- 修正案: M1 のテストで、rollback を panic させる前に別スレッドを `read_cell` で待たせ（m1 のテストと同じ形）、
  そのスレッドが timeout 内に `PoisonedError` で戻ることを確かめる。上の変異で落ちることを確認する。

### n2（nit）: M1 テストの main スレッドの確認が何も検査していない

- 根拠: 末尾の `try: wb.read_cell(0, "A1") except R.PoisonedError: pass` は、呼び出しが成功しても通る。
- 修正案: `with pytest.raises(R.PoisonedError)` 相当（subprocess 内なので `try/except/else: raise AssertionError`）にする。

## 確認したこと（問題なし）

- 変異（手書き、コミットしない）: `end` の `catch_unwind` を外すと
  `test_a_panicking_rollback_in_exit_releases_the_owner_and_poisons_the_handle` が落ちる（作者の主張どおり）。
- `resume_unwind` は `py.detach` の外へ unwind し、pymethod 境界で `PanicException` になる（worker で確認）。
  再 panic は panic hook を通らないが、panic count は上がるので guard の drop で poison が立つ（p1 で確認）。
- hook は one-shot（`swap(0)`）。arm したまま成功したブロックの後では次の rollback に効く（docstring の「next rollback」どおり。
  テスト専用なので問題にしない）。
- ローカル実行（リポジトリ外の venv、CI と同じ maturin 引数）: release wheel `-m "not fault_injection"` 249 passed / 2 skipped、
  fault-injection wheel `-m fault_injection` 14 passed。
- CI（7a96993e、レビュー時点）: Python binding (ubuntu)、libreoffice、各 read-back、Node/TypeScript は緑。
  Rust 1.99（test/clippy/codegen）と Python binding (windows) は実行中。マージ前に全緑を確認すること。
- 他の open PR で `bindings/python/src/handles.rs`・`workbook.rs`・`tests/test_transactions.py` に触るものは無い。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
