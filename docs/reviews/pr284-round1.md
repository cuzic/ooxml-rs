# PR #284 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3b @ 25a14f6718833fc9a1bed77a1e3e038954c06dd3

## 結論（先に）

`truncate` 本体（検証→切る→`generation`→eager replay、`Broken { at }` からの回復、id カウンタを戻さない、
`next_seq = t + 1`）は正しく、拒否はすべて `&self` の検証で何も変えない。oracle 8 は既定件数で通る。
ただし U8 が `begin()` で取る **`current_seq()` が、panic した呼び出しの未確定の seq を返す**。
その後のロールバックは黙って何もせず、トランザクション内の書き込みが残る（M1）。
converged: **no**（Major 1）。

## 前ラウンドの解消状況

round 1 のため無し。

## Findings

### M1（Major）: `current_seq()` は stale mark を見ない。panic した呼び出しの後に取ると、ロールバックが黙って効かない

- 根拠: `append_inner` は `self.next_seq += 1` と log への push を `r2` の**前**に行う（mod.rs:535）。
  `r2` で panic すると stale mark が残り、`next_seq` は進んだまま。`current_seq()`（truncate.rs:35）は
  `self.next_seq - 1` をそのまま返し、settle しない。次の呼び出しの settle が panic した op を取り消し、
  その seq を**次の op が取り直す**。プローブ（`tests/truncate.rs` に一時追加、コミットしていない）:

  ```rust
  put(&mut j, num("A2", 9.0));                 // seq 1
  j.fail_restore_once = Some(true);             // r2 の restore で panic
  catch_unwind(|| j.append(Api::Native, num("A2", 2.0)));  // seq 2 を取って panic
  let begin = j.current_seq();                  // => 2（stale = true）
  let s = put(&mut j, num("B2", 77.0));         // settle の後、seq 2 を取り直す
  j.truncate(begin);                            // => Ok(())、seq == current_seq なので何もしない
  j.read_normalized(0, at("B2"))                // => Number(77.0)
  ```

  出力: `begin = 2, next_seq = 3, stale = true` / `tx op seq = 2` / `truncate = Ok(())` /
  `B2 after rollback = Number(77.0)`。保存結果は `set(A2,9)` だけの Journal と異なる。
  PyO3 は panic を `PanicException` にして `Workbook` オブジェクトを残すので、Python から
  `try: ... except` の後に `with wb.transaction():` に入る経路は現実にある（§3.3 が panic 後の継続を設計している）。
  `Ok` での黙った誤り（ロールバックしたはずの書き込みが保存される）。
- 修正案: `current_seq()` を stale mark に合わせる（`self.stale.map_or(self.next_seq, |m| m.next_seq) - 1`、
  または `&mut self` で settle してから返す）。上のプローブを固定ケースにし、mark を見ない変異で落ちることを確かめる。
  PR 本文の U8 向けの説明に「panic の後でも `current_seq()` は受理済みの最後の seq」と書く。

### m1（Minor）: U8 向けの「呼べる API」の説明は、`bindings/python` からは呼べない

- 根拠: `crates/ooxml-xlsx/src/lib.rs:82` は `mod journal;`（非公開）で、`Journal`・`JournalError`・
  `truncate`・`current_seq` はすべて `pub(crate)`。U8 は `bindings/python`（別 crate）に入るので、
  このままでは `truncate` も `append` も `save` も呼べない。owner 決定 1（「U8 は J3b で unblock」）は、
  ooxml-xlsx 側に公開のセッション型（とエラーの公開型）を誰かが作る前提でしか成り立たない。
- 修正案: PR 本文の U8 節に「公開の facade は U8（または J4）が ooxml-xlsx に足す。ここでは `pub(crate)`」と書き、
  `TruncatePastEnd` などを公開エラーにどう写すかを Open question に残す。

### m2（Minor）: oracle 8 は sheet op と splice を生成せず、`calcs` を切る経路を確かめていない

- 根拠: `case_s` / `structural_case_s`（oracle1.rs:421, 446）は keyed・barrier・行列の構造操作だけを引く。
  `calcs`（sheet op の記録）は sheet op でしか生じないので、`calcs.split_off` と replay による記録の削除を
  見るテストが無い。`observe` は vectors・tombstones・epoch・carried・`calcs` を直接比べず、bytes に任せている。
  挙動は正しい: sheets.rs の `replay_reproduces_vectors_records_and_bytes` の op 列（add/move/rename/delete、
  formula）と splice の列（行・列の splice、構造操作、書き込み）を、保存なし・途中保存ありで全ての切り口で
  truncate し、`replay::tests::same`（ids 写像、epoch、`calcs`、carried、tracked、shadow bytes）、echo ends、
  保存バイト、続けて同じ op を足した後の保存バイトが新しい Journal と一致した（プローブ、コミットしていない）。
- 修正案: この 2 つを固定ケースとして足す（`same` で比べる）。oracle 8 の比較にも `same` を使う。

### n1（nit）: 拒否テストの `Frozen` は raw_input・ids・vectors・tombstones・`calcs`・carried・commit_mark を含まない

`check_truncate` が `&self` なので挙動は正しいが、規則（Err ⇒ 全状態同一）を固定するなら `same` 相当で比べる。

### n2（nit）: `KeepsEndsAboveT` は実装の変異ではない

`truncate` の `echo_ends.retain(..)` は、replay が `echo_ends` を消して作り直すので（J3a の `seed_keys` でも同じ）
死んだコードで、その行を消す変異は等価である。スイッチは「replay の後に ends を戻す」という別の実装を模している。
観測される性質の回帰テストとしては意味があるが、J3e の ledger では「retain の削除は等価、スイッチは合成の変異」と書く。
`calcs.split_off` も同様に冗長。

### n3（nit）: ADR の文面との差は note が要る

§10.3 は「shadow を stale にして次の読みで replay」（遅延）、§12 の表に `TruncatePastEnd` が無い。
eager（設計者決定 2）と `TruncatePastEnd`（owner 決定 3）は PR 本文に書いてあるので、J3e の note で ADR に反映する。

## その他の確認結果（指摘なし）

- 拒否（`TruncateBeforeCommit`、`TruncatePastEnd`、`Broken { at }` で `seq > at`、`TruncateInsideCall`）は
  settle の後の `check_truncate(&self)` で決まり、何も変えない。settle が動くのは前の呼び出しが panic したときだけで、
  ほかの呼び出しと同じ。
- replay の失敗は `truncate` の `Err(Internal)` になり、`broken = true`、`at = commit_mark`。`truncate(at)` が
  `broken` を下ろして空の log から作り直す。replay 中の panic も `broken` が残る（replay が先に立てる）。
- id カウンタは戻らず、切った op の ids は再発行されない（`RollsBackIdCounter` で確認）。`next_seq = t + 1`。
- 保存失敗で壊れた場合も `commit_mark` は保存前のまま（commit.rs:552 は成功時のみ）。
- oracle 8（`truncate_equals_never_having_had_the_ops`、`..._with_structural_ops`、既定 256 件）と
  カバレッジテストを含む `journal::tests::truncate` 14 件が通る（80 s）。カバレッジ:
  `cut: 206, kept_all: 53, saved_before: 71, structural: 264, below_mark: 38, skipped: 3`。
- 「保存後に `set(k,y)`、`truncate(mark)` で record が再び echo する」は J3a/J3b の後に入る方へ回す（指摘にしない）。
- 干渉: #285（J3a）は `replay.rs` の `keys`/`echo_ends` の clear を `seed_keys(true)` に替える。
  後に入る方が `truncate` の `echo_ends.retain` との関係（n2）と上の record のケースを片付ける。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 3）
