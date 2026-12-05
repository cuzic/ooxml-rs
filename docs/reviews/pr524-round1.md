# PR #524 レビュー（Opus, round 1）

対象: impl/0023-u8b2-python-transactions @ ee005975715f519f1c1c6aa2f765c4259693cac4

## 結論（先に）

待機（GIL 解放・condvar・ループでの owner 再確認）、他スレッドの呼び出しが span に入らないこと、
`save`/`to_bytes` の拒否、`with` 内 panic の回復、トランザクション外の poison は ADR-0023 §11.1/§11.2 どおりで、
テストも揃っている。ただし `__exit__` の通常経路（`handles::end`）で rollback（`truncate`）自体が panic すると、
owner が残ったまま mutex が poison し、**他のすべてのスレッドが永久に待つ**（プローブで再現）。
`recover()` には同じ理由で `catch_unwind` があるのに `end` には無い。converged: no（Major 1）。

## 前ラウンドの解消状況

round 1 のため無し。

## 作者の Open questions への判断

- **`__exit__` 内の truncate 失敗が未テスト**: `Err` を返す経路は読んで正しい（owner を消し `notify_all` してから
  `RollbackFailed` を返し、`__exit__` が元の例外を `__cause__` に付ける）。follow-up で可。ただし「公開 Journal に
  hook が無いのでテスト不能」は binding 側では成り立たない（m1）。panic する経路は M1。
- **binding の kind が `(crate, kind)` 表に無い**: `convert_binding` が自前で分類し、
  `test_save_and_to_bytes_are_refused_inside_a_transaction` が `RefusedError` かつ `("binding","TransactionOpen")` を固定している。可。
- **panic したスレッドが二度と handle に触らないと他スレッドが待ち続ける**: `with` 内の呼び出しの panic は
  `PanicException`（`BaseException`）として `with` を抜けるので、`__exit__` が必ず owner スレッドで `end` を呼び、
  `recover` が truncate・poison 解除・owner 解除・`notify_all` を行う（`test_waiting_threads_resume_after_the_owner_panics_and_recovers`
  で確認）。ブロック内で panic を捕まえてそのまま留まる場合に他スレッドが待つのは、開いているトランザクション一般と同じで
  §11.2 が許している。手動 `__enter__` だけで放置する場合も同じ。したがってこの記述自体は Major ではない。
  ただし `__exit__` の rollback が panic する場合は回復が行われず、まさにこの状態になる（M1）。

## Findings

### M1（Major）: `__exit__` の rollback が panic すると owner が残り、他スレッドが永久に待つ

- 根拠: `bindings/python/src/handles.rs` の `end`。poison していない通常経路では
  `(ops.rollback)(&mut guard.value, entry)` を `catch_unwind` 無しで呼ぶ。ここで panic すると guard が unwind 中に
  drop されて mutex が poison し、`guard.owner = None` と `notify_all` に届かない。以後 `acquire` は
  他スレッドから見て `Some(owner)` なので `condvar.wait` を続ける。owner スレッドは `with` を抜けており、二度と
  handle に触らなければ回復しない。同じファイルの `recover()` はコメントで「a second panic here must not keep the owner
  set (other threads would wait forever)」として `catch_unwind` しているのに、`end` の通常経路は守られていない
  （§11.2 の「clear the owner, notify_all」がすべての出口で成り立たない）。
- プローブ（コミットしない）: `journal_handle` の rollback を環境変数で panic させる wheel を作り、
  worker スレッドで `with wb.transaction(): wb.write_cells(...); raise KeyError` → `__exit__` が `PanicException` を出して
  worker は終了。その後、別スレッドの `wb.read_cell` も main スレッドの `wb.read_cell` も返らず、プロセスごと
  timeout で止まった（main スレッドも owner ではないので待つ）。
  `truncate` は replay と fast path（`accept` の再適用を含む）を通るので、バグによる panic は現実にあり得る経路で、
  ADR-0024 側も「a panic leaves this mark」と panic を想定している。
- 修正案: `end` の rollback を `recover` と同じく `catch_unwind` で包み、panic でも owner を消して `notify_all` し、
  poison は残す（rollback が終わっていないので `HandlePoisoned` で全員に失敗させる）か、`recover` を共通化して使う。
  テストは fault-injection wheel 限定の binding 側 hook（例: 次の rollback を panic / `Err` にする `Workbook.__inject_rollback_fault`、
  `TxnOps` を差し替えるだけで Journal に触れない）で、subprocess + timeout の形で「他スレッドが戻り `PoisonedError`
  （または回復）になる」を固定する。変異: `catch_unwind` を外すと timeout で落ちること。

### m1（Minor）: truncate 失敗（`Err`）の `__exit__` 経路にテストが無い

- 根拠: PR 本文と ADR note は「公開 Journal に hook が無いので不能」とするが、rollback は `TxnOps::rollback` の
  fn ポインタなので、binding の fault-injection ビルドだけで失敗を差し込める（M1 の修正案と同じ hook）。
  コードは読んで正しい（owner 解除・notify・`__cause__` の連結）。
- 修正案: M1 の hook で `Err` 側も 1 本テストし、例外の種別・`__cause__`・他スレッドの再開・以後の呼び出しを確認する。

### m2（Minor）: owner が OS スレッドなので、同じスレッドの asyncio タスクは span に入る（文書に無い）

- 根拠: `async def` 内で `with wb.transaction(): ... await ...` とすると、同じイベントループの別タスクの
  `wb.write_cells` は `owner == me` で待たずに実行され、ロールバックで消える（またはコミットに含まれる）。
  §11.2 は owner を OS スレッドと定めているので設計どおりだが、docstring（`Workbook.transaction`）は
  「Enter and exit the block on one thread」までで、coroutine/greenlet を跨ぐ利用が危険なことを書いていない。
- 修正案: docstring と ADR note に「トランザクション中に await しない（同じスレッドの他タスクは排他されない）」を足す。

### n1（nit）: `end` の NotOwner 分岐が他スレッドの `recovered` を消す

- 根拠: `guard.recovered.take() == Some(me)` は一致しなくても `take()` する。誤用（他スレッドからの `__exit__`）の後で、
  ブロック内回復済みの本来の owner の `__exit__` が `RuntimeError` になる。
- 修正案: `if guard.recovered == Some(me) { guard.recovered = None; return Done; }`。

## 確認したこと（問題なし）

- すべての lock/wait は `py.detach` 内（`acquire`、`begin`、`end`）。`wait` はループで owner を再確認し、
  `notify_all` は owner を変えた直後に guard を保持したまま行う（lost wakeup 無し）。poison 中の `wait` も
  `into_inner` でループに戻るだけで busy loop にならない。
- span への混入: 非 owner は `begin`・`run`・`run_commit` のどれでも待つ。`save`/`to_bytes` 以外にコミットする経路は
  無い（`commit_mark` を動かすのは `Inner::save` だけ）。他の handle（docx/pptx）は `txn: None`。
- `__enter__` の失敗（Nested/Poisoned/Recovered）は slot を変えない。他スレッドからの `__exit__` は `RuntimeError` で無変更。
- トランザクション外の panic は従来どおり `HandlePoisoned`（`test_a_panic_outside_a_transaction_poisons_the_handle`）。
- ローカル実行（リポジトリ外の venv）: release wheel `-m "not fault_injection"` 249 passed / 2 skipped、
  fault-injection wheel `-m fault_injection` 12 passed。fault-injection wheel で、トランザクション内に fault を仕込んで
  `__exit__` させても truncate は replay で吸収され失敗しなかった（公開 hook からは M1/m1 の経路に届かない）。
- CI（レビュー時点）: Python binding (ubuntu)・libreoffice・各 read-back・Node は緑。Rust 1.99 と Windows は実行中。
- 他の open PR で `handles.rs`/`workbook.rs`/`journal/public.rs` に触るものは無い。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
