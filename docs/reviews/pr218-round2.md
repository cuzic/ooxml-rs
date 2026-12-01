# PR #218 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1c2 @ 9df5eddec07be1fca57cf885d24c65df93596221

## 結論（先に）
M1 は直った。`replayable()` から `p.is_empty()` を外しただけで、`attributes()` は無変更なので
逐次側の挙動は変わらない（空パスワードの `protect_workbook` は逐次では従来どおり OS の salt で受理）。
保護の全組み合わせ（sheet/workbook × パスワード None/空/非空 × legacy × salt × spin count 既定/0/上限超え、72 通り）を
プローブし、受理はすべて replay でバイト一致かつ逐次と P で一致、拒否はすべて shadow 無変更・seq 非消費だった。
新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。プローブ（下記）で、salt を引く呼び出しは workbook の空パスワード（salt なし、legacy なし）を含めて
  すべて `Unsupported { protect_*_salted_by_os }`、shadow バイト同一・`next_seq` 不変・save 出力は拒否前と P で一致。
  `with_salt` 付きの空パスワードは受理され replay 一致。c12 に両方が入った。
- m1: 解消。c14 が thread を持つ Base で `remove_comment_thread` を受理し、Pair・replay・save を確かめる。
- m2: 概ね解消（下の m1 に残り）。`a_mixed_sequence_accepts_every_removal_and_edit_kind` が keyed op を挟んだ固定列で
  削除・変更系 11 種の受理を必須にした。
- m3: PR 本文に note として記録（コード変更なし）。了承。

## M1 プローブの詳細
Base は `oracle_workbook("A1:C5")` に `AddRowBreak(2)` を 1 つ載せた Journal。各 `ProtectSheet`/`ProtectWorkbook` を
`append` し、`Ok` なら `rebuild()` 前後の `to_bytes()` を比較、同じ列を逐次で当てたものと `project` で比較。
`Err` なら shadow バイトと `next_seq` を比較し、`save()` を拒否前の逐次出力と比較。結果:
- 受理 60 件: replay 一致 60、逐次と P 一致 60。逐次を 2 回走らせてバイトが変わる（OS salt）呼び出しは 1 件も受理されていない。
- 拒否 12 件: SHA-512 かつ salt なしかつ空でないパスワード（sheet の `""` は `None` 化されるので受理、workbook の `""` は拒否）
  → `Unsupported`; salt 付きで spin count 上限超え → `Op(InvalidSpinCount)`。すべて無変更。
- salt なし・上限超え spin のときの拒否の種類（逐次 `InvalidSpinCount`、Journal `Unsupported`）は round 1 の観察どおり。
  workbook の空パスワードでも同じ形になった（どちらも無変更の拒否）。

## Findings

### m1（Minor）: 新しい混在列テストは `set_note_text` `table_style` `table_filter_button` の replay 欠落を検出しない
- 根拠: `replay_log` に「Debug 表現が指定名を含む op を飛ばす」手書き変異を入れて
  `a_mixed_sequence_accepts_every_removal_and_edit_kind` を回した。`RemoveHyperlink` `RemoveValidation` `RemoveNote`
  `RemoveImage` `RemoveTable` `ViewSelection` `FreezePanes` `RightToLeft` は落ちるが、`SetNoteText` `SetTableStyle`
  `SetTableFilterButton` は通る。列の中で note は直後に `Note{kind:2}`（削除）、表は最後に `Table{kind:1}`（削除）されるので、
  変更の結果が消えて replay 比較に現れない。tally は accept 側で数えるので受理の必須チェックは満たされる。
  スイート全体では `SetNoteText` は c02 が、`SetTableStyle`/`SetTableFilterButton` は
  `the_generator_accepts_every_part_two_barrier_kind` が落とすので、実害は無い（ガードの穴）。
- 修正案: 列で `set_note_text` と表の変更の後、削除の前に `rebuild()` とバイト比較を入れるか、削除を別の note/表に向ける。

### 観察（指摘ではない）
- ブランチは origin/main（598647f3、#215 J1f）を含まない。`git merge-tree` で衝突なし。
  一時ブランチで main を取り込み `cargo test -p ooxml-xlsx --all-features --lib journal::` を回した結果: 188 passed, 0 failed（6 ignored）。
  取り込みはマージ時（Codex）に行う。
- Journal から使える他の乱数源も確認した: condfmt の拡張ルール GUID（`write_extended_*`）と thread の GUID
  （`add_comment`/`reply`）は Journal の op から到達しない（後者は Unsupported）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
