# PR #285 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3a @ 9c03babd456cf191a27092955e31dce9ac2d1739

## 結論（先に）
echo record の設計（save の最後、失敗し得ない区間で `records` を入れ替え、replay と save の両方で
`seed_keys` から key index を作る）は正しく、プローブした経路（行・列・シートの削除、rename による
record の formula 書き換え、barrier、拒否された append、失敗した save、dead id の非再発行）はすべて
期待どおり動いた。ただし §10.1 の「古い record が中身のある 2 回目の save を越えて引き継がれる」経路を
殺すテストが無い（手書き変異が全テストを通る）。converged: **no**（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## 設計者が受け入れた主張の検証（MapMark に record の種を持たせない）
- `records` を書き換えるのは `save_inner` 末尾（`compact_records` は読むだけで、結果は
  `SaveStep::Swap` の後に入れる）だけ。commit.rs:531–539。失敗した save では records/keys/ends が
  変わらない（`a_failed_save_leaves_the_records_keys_and_ends_unchanged`、7 ステップすべて）。
- `replay_inner` は `seed_keys(true)` で records から keys を作り、ends を空にする（replay.rs:249）。
  したがって J3b の `truncate(mark)` は replay だけで record の echo を戻せる。
  **主張は成り立つ**。共有の固定ケース（save 後に `set(k,y)`、`truncate(mark)` で record に戻る）は
  後からマージする方が書く、で問題ない。

## プローブ（コミットしていない）
`tests/sheets.rs` に一時テストを足して確認。すべて期待どおり。
1. シート `Sc` の B2 を書いて save → record あり → `delete_sheet(Sc)` で終わる → `rebuild` 後も終わったまま → 次の save で records 空。
2. `A9 = Sb!A1+1` を書いて save → `rename(Sb, Sx)` で record が終わる（owner 決定 2、シート操作の経路）。
3. `cell` 1 件と `write_cells` 2 件を書いて save → 別のセルを書いて 2 回目の save → B2 と C3 の record が
   引き継がれ、C3 は `Write(Number(2.0))` のその 1 件の値だけを持つ（決定 4）。
4. save 後に record のキーへ NaN を書いて拒否 → `echo_seq` は変わらず、次の save は前の出力とバイト単位で同一。
5. 行 5 を削除して save → tombstone を消した後も `cell_index(k5)` は `None`。50 行を挿入しても、replay しても
   `None` のまま（再発行されない。oracle 6 の条項）。`dead`/`dead_sheets` を読むのは replay の復元と
   mutant だけで、`StaleHandle` はベクタの検索で判定しているので、消しても名前解決は変わらない。

oracle 7（`oracle_7_keyed_cases`、`oracle_7_structural_cases`）を既定の 256 件で 1 回実行: 両方 ok（85 秒）。

## Findings

### M1（Major）: record の引き継ぎ（`seq <= commit_mark` の枝）を殺すテストが無い
- 根拠: view.rs `compact_records` の
  `self.records.get(key).filter(|r| r.seq == seq).cloned()` を `None` に置き換える手書き変異
  （＝中身のある 2 回目の save で session 1 の record がすべて黙って消える。§10.1 違反）で
  `cargo test -p ooxml-xlsx --all-features --lib journal::` を回すと、失敗したのは
  `an_ended_record_is_dropped_at_the_next_save` の **mutant 側の catch_unwind だけ**（この変異が
  `SaveKeepsEndedRecord` を覆い隠したため。本体の `scenario(None)` は通る）と、私のプローブ 3 だけだった。
  oracle 7 の生成テストは 2 回目の save を空の Journal で行い、`save()` が log 空の早期 return
  （commit.rs:406）で Base をそのまま返すので、`compact_records` は 2 回目に一度も走らない。
  `a_font_record_survives_set_fill…` は 2 回目の save をしない。`a_failed_save…` は save を失敗させる。
- 修正案: oracle 7 の生成ケースに「save → 生成した session 2 の ops → save」を加え、session 1 の record
  のうち session 2 で終わらなかったものが 2 回目の save の後も同じ値で読めること、終わったものは消える
  ことを確かめる。あわせて固定ケースと mutant（例 `DropCarriedRecords`）を足す。

### m1（Minor）: 生成 oracle 7 が「§6.1 のとおり終わる」側と session 2 のある replay を見ていない
- 根拠: `check_compaction` の `rebuild` は log が空の状態で走るので、record の種から ends を作り直す経路
  （session 2 の ops が record を終わらせた後の replay）は固定ケース
  `a_replay_after_a_save_rebuilds_the_keys_and_the_ends` だけが見ている。M1 の session 2 を足せば同時に埋まる。
  また「every CellKey resolves to the same index」は live echo を持つキーだけで確かめている。
- 修正案: M1 の拡張の中で、save 前に保持したすべての `CellKey`（`tracked` のキーを含む）について
  save 後と replay 後の `cell_index` を比べる。

### m2（Minor）: 追記された proptest の seed（`proptest-regressions/journal/tests/compaction.txt`）を削除した
- 根拠: ブリーフと作業規則は追記された seed を消さないことを求めている。テストハーネス側のバグで生じた
  seed でも、今は通る回帰ケースとして残す価値がある。ファイルはコミットされておらず、
  worktree（`git worktree list` の j3a）にも無いので復元できない。
- 修正案: 復元は不要（不能）。PR 本文に「ハーネスの不具合で出た seed を消した」と記録し、以後は消さない。
  M1 の拡張で新しい seed が出たらコミットする。

### n1（nit）: 古くなったコメント
- commit.rs:531 「(Echo records and the key index after a save are J1d.)」は今の挙動と合わない。
- view.rs `formula_echo_texts` の doc「the keys of the formula ops since the commit mark (§6.1)」は
  owner 決定 2 で record も含むようになった。

## 反転した 2 つの既存テストについて
- `a_failed_append_leaves_no_echo_and_the_save_keeps_the_live_one`: 旧アサートは §10.1 の
  「Origins are not folded away … echo record」を J3 まで延期した J1d の暫定挙動（post-acceptance note J1d (a)）を
  確かめていた。新しい挙動は §10.1 どおり。失敗した append が echo を残さないという本来の検査は残っている。
- `ids_survive_a_save_and_a_replay`: 旧アサートは save 後も tombstone が残ることを見ていたが、§5.5
  「Dead ids stay in a tombstone set until compaction (§10)」と設計者決定 5 により、save で消すのが ADR の挙動。
  「カウンタは戻らない、新しいシートは新しい id」の検査は残っている。**どちらも弱めた検査ではない**。

## 他の open PR との干渉
#284（J3b）が mod.rs・replay.rs・view.rs・commit.rs・tests/view.rs に触る。J3b の truncate は replay で
状態を作り直すので、マージ後は `seed_keys(true)` を通る。後からマージする側が `truncate(mark)` の固定ケースを書く。
#280（J3c）とはテストファイルだけが重なる可能性あり（衝突は機械的）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
