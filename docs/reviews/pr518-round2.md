# PR #518 レビュー（Opus, round 2）

対象: impl/0023-u8a-public-journal @ d1cd7bef1fee94082c96df2a0e1f082ada576db8
（round 1 の head f675912d、レビューコミット 76501ceb からの差分）

## 結論（先に）
round 1 の Major 4 件と Minor 3 件は挙動で解消を確認した。無編集の `save` は第三者 fixture で入力とバイト単位で一致し、
`to_bytes()` とも一致する。`Package::save` を `write_atomic_with` に寄せた変更は、一時ファイル・`sync_all`・rename・失敗時の掃除・
rename 前に閉じる順序を保っており、挙動の後退は見つからない。Python binding（ubuntu/windows）と python-pptx オラクルの CI は緑。
新しい指摘は doc の食い違い 1 件（Minor）と診断情報の欠落 1 件（nit）だけ。
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）。

## 前ラウンドの解消状況
- M1 解消: `reference/fixtures/xlsx/{poi,poi-phase2,synthetic,calamine}` の `Journal::from_bytes` が通る 55 件（2 件は open で拒否）で、
  無編集の `save(out)` → `read(out) == input == to_bytes()` が **55 件すべて一致**（round 1 では 30 件が不一致）。同じパスへの 2 回目の
  `save`（既存ファイルの置き換え）も入力と一致。追加テスト `save_writes_the_bytes_of_to_bytes_for_reference_fixtures` も通る。
- M2 解消: `bindings/python/src/errors.rs` の表に 5 kind（`JournalUnsupported`/`JournalInternal`/`StaleHandle`/`TruncateRefused` → `Refused`、
  `JournalBroken` → `Poisoned`）があり、`test_errors.py` の期待表も同じ。指示された設計（ADR-0023 §11.2/§11.3）どおり。
  CI `Python binding (ubuntu-latest)` / `(windows-latest)` は head で pass。
- M3 解消: 内部の `write_changed_cells`/`clear_range` は `api: Api` を受け取り、公開側は `self.api` を渡す。`api_python_marks_range_writes` は
  2 op とも `Api::Python` を確認する。
- M4 解消: `sheet_names(&mut self) -> Result<Vec<String>>` と `edit_refusal(&mut self)` は先に `enter()`（broken なら拒否、stale/poisoned なら
  settle）を通る。fault-injection のテスト 2 件（panic 後に名前が戻る、poisoned な shadow を報告しない）が通る。
- m1 解消（ただし下の m1 を参照）: `run` が `Internal` かつ `inner.broken` を `JournalBroken` にし、`error.rs` の doc と ADR の表も合わせた。
  `a_failed_replay_is_reported_as_broken` が通る。
- m2 解消: 型の doc の例外に `save` の書き込み失敗（commit 済み）が入った。
- m3 解消: `a_broken_journal_refuses_every_method` が全公開メソッド（読み・書き・`to_bytes`・`save`）の `JournalBroken` と、
  `save` がファイルを作らないこと、`truncate(commit_mark)` で回復することを確かめる。

## 検証したこと（問題なし）
- `write_atomic_with` の順序: `write(file)?.sync_all()?;` の一時値の `File` は文の終わりで drop されるので、rename の前に閉じる
  （旧コードの内側ブロックと同じ。Windows で開いたままの rename にならない）。書き込みや sync の失敗時は `File` が閉じたあとで
  一時ファイルを消す。`create_temp` は変わっていないので、一時ファイルの作り方・権限・既存ファイルの置き換え（`fs::rename`）は
  `Package::save` の以前の挙動と同じ。プローブ: `Workbook::save` の出力 = `to_bytes()`、存在しないディレクトリへの
  `Workbook::save`/`Journal::save` は `Err` で、ディレクトリに一時ファイルが残らない。
- `write_atomic` は公開 API として妥当: 戻り値は `ooxml_core::Result`（失敗は `Error::Io`、ファイル名の無いパスは `InvalidInput`）、
  doc は原子性と失敗時の掃除を書いている。core の単体テストは上書き・失敗時の残骸なし・`/` の拒否を見る。
- `run` の分岐: `recover`/`rebuild` が `broken = true` にするのは replay 失敗のときだけで、その時の戻り値は必ず `Internal`。
  `run` はこれを `JournalBroken` に変え、replay が成功した `Internal` は `JournalInternal` のまま（`Refused` で正しい）。
  `enter` は broken を先に拒否するので、既に broken な Journal から `JournalInternal` が出る経路は無い。
- `write_changed_cells` の FWR は `enter` より前に `JournalUnsupported` で拒否する（broken な Journal でも `JournalBroken` ではなく
  `JournalUnsupported` になる）。どちらも無変更なので問題ない。
- 他の open PR（#516, #507, #491, #276, #497, #196）は `package.rs`、`ooxml-core/src/lib.rs`、`journal/{public,range_writes}.rs`、
  `bindings/python/src/errors.rs`、`xlsx/src/error.rs` に触れていない。

## Findings

### m1（Minor）: 公開 `truncate` の doc が「replay の失敗は `JournalInternal`」のまま
- 根拠: `crates/ooxml-xlsx/src/journal/public.rs` の `truncate` の `# Errors` は「[`Error::JournalInternal`] if the replay failed
  (the Journal is then broken at the commit mark)」と書く。round 1 m1 の修正で `truncate` も `run` を通るため、`rebuild` の失敗
  （`broken = true` + `Internal`）は `JournalBroken` として返る。Python 側の割り当て（`JournalInternal` = Refused で「使える」）と
  食い違う記述が残っている。
- 修正案: 「replay が失敗したら [`Error::JournalBroken`]（commit mark で broken。`truncate(commit_mark)` だけが通る）」に直す。

### n1（nit）: `JournalBroken` に replay 失敗の原因が残らない
- 根拠: 以前は replay の失敗が `JournalInternal { source: <replay のエラー> }` で返っていたが、`run` はそれを捨てて
  `JournalBroken { at }` だけを返す。挙動は正しく、ADR の表どおりだが、壊れた原因の診断ができない。
- 修正案: follow-up で `JournalBroken` に任意の `source` を持たせるか、doc に「原因は保持しない」と書く。

## CI（head d1cd7bef）
Python binding（ubuntu/windows）、pptx T3 read-back（python-pptx）、docx/openpyxl read-back、libreoffice、XLSX package の各ジョブは pass。
`test, clippy, codegen --check` は本レビューの時点で実行中（pending。マージ前に緑を確認すること）。手元では `ooxml-xlsx`（`--all-features`、journal の lib テストと
`journal_public`）と `ooxml-core` の対象テストが通った（xlsx lib の journal フィルタ 611 件、`ooxml-core` 全テスト、いずれも ok）。手書き変異: `write_atomic_with` の失敗時の一時ファイル削除を外すと `write_atomic_writes_the_bytes_and_leaves_no_temporary` が落ちる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
