# PR #661 レビュー（Opus, round 1）

対象: fix/xlsx-journal-copy-strips @ 3d137e185eb4576e6a9f9d123fca11a5a8af32b6

## 結論（先に）
「ライブラリは正しく、harness が誤り」は確かめた。削除されたシートは出力に無いので、そのセルの strip は保存に効かない。
Journal 側（`log_calc_flags`）が削除済みシートの strip を落とすのは正しく、逐次側も同じシートを消す。誤りは、`Model::apply_sheet` が
delete を無視していたことにある。そのため、削除したコピーの id が位置に残り、後から追加したシートがその id を引き継いでいた。
今回の修正は `alive` フィルタを広げておらず、生きているコピーの strip は今も要求される（下の変異 L）。
**converged: yes**（Blocker 0 / Major 0 / Minor 2 / nit 1）。マージは CI の `test, clippy, codegen --check` が緑になってから
（レビュー時点では pending）。

## 前ラウンドの解消状況
- 初回。#556 round 1 m1（Model が delete と途中への add を追わない）のうち、delete はこの PR で解消した。
  `by_id` の期待値を 2 から 3 に変えたのは、m1 が求めていた正しい値（Sd の Base id）に合わせた変更で、検出力は下がっていない（変異 A）。
  途中への add は未解消（m1 下記）。

## 確認したこと
- ライブラリ側: `log_calc_flags` は `j.sheet_index_of(s).is_some()` で削除済みシートの strip を落とす。逐次側の `wanted` は、
  `alive` = 現在の各位置の `model.sheet_id` で絞る。両側とも、同じ `Model` の位置→id 写像を通る（`log_test_id`）。
  修正前は、削除したコピーの位置 2 が 1001 のまま残っていた。そこに追加したシートが 1001 になり、死んだコピーの strip が wanted に入っていた。
- ADR-0024 の許される差（逐次側の strip ⊆ Journal の記録、ただし削除済みシートは除く）は変わっていない。変わったのは id の写像だけ。
- 生成器（`SheetG::input`）は、末尾の session シートしか消さず、末尾にしか add しない。copy は任意の位置に入るが、`extend` で
  それまでの位置を固定してから入れる。このため生成ケースでは、未登録の位置 p に割り当てる fallback の id p が、生きている別のシートの id と
  衝突しない（id k のシートは常に位置 ≥ k にある）。
- oracle 12・14（`commit.rs`、`fast.rs`）は `Model` を使わない。oracle 13（`bisim.rs`）は `drive` を通るので、同じ修正済みの model で
  検査する。出力どうしの比較は model に依存しない。検出力が下がる経路は見つからなかった。
- `probe_doc` と `probe_strips` も同じ `apply_sheet` を通る。delete を含む probe でも、位置→id は逐次側と一致する。
- #659（同じ `mod.rs` に触る）とは、`git merge-tree` で衝突しない。

## 変異（手書き、コミットしない。ローカルで `tools/heavy.sh` 経由）
- 一時的なプローブテスト（i）: コピー → Sheet1 の列削除 → 追加（コピーは消さない）。（ii）: コピー → 2 つ目のコピー → 列削除 →
  2 つ目を削除 → 追加。どちらも修正後の head で通る。
- **変異 L（ライブラリ）**: `structural.rs` の `id_calc` が `SheetId::New` のシートの strip を落とすようにした。結果:
  固定テストは通る（コピーは削除済みなので正しい）。プローブ i と ii は `the Journal's records lack [(1001, …)]` で落ちる。
  つまり修正後も、生きているコピーの strip を記録し忘れるバグは捕まる。(ii) で、後のコピーを削除しても前のコピーの id は alive のまま残る。
- **変異 A（harness）**: delete の分岐で `remove(position)` を `pop()` に変えた（生成器が作る末尾の削除とは区別がつかない）。結果:
  `by_id::the_structural_sheet_record_is_by_id_after_a_delete_and_a_position_after_an_add` が落ちる。途中の削除を見ているのは、
  更新した by_id のテストだけである。
- PR 本文の変異（`remove` を消す）とあわせて、固定テスト・by_id・`sheets::` は base で 63 件すべて通る。

## Findings

### m1（Minor）: 途中への add を追わないため、途中の delete の後に add すると、2 つのシートが同じ id になる
- 根拠: Add は `sheets` に何も入れず、位置 p の id は fallback の p になる。`sheets::book()`（Sa..Sd）で `del("Sb")` の後に
  `add("Sn", 3)` をすると、model は `[0, 2, 3]` になる。`sheet_id(2) = 3`（Sd）と `sheet_id(3) = 3`（Sn）が衝突する。
  id をキーにした `Doc::of_model` では、片方のシートが比較から消える。修正前は「位置がずれる」誤りで、修正後は「id が衝突する」誤りになった。
  `sheet_position(死んだ Base id)` も fallback で、別の生きているシートの位置を返す。生成器は Base シートを消さず、末尾にしか add しないので、
  生成ケースには影響しない。手書きのテストでは、`sheets.rs` の `del` / `add` の組み合わせ（途中の add の後の delete など）で、
  写像が誤ったまま検査している。
- 修正案（follow-up）: Add/AddChart でも `extend(..sheets_before)` してから、`position` に一意の id（copy と同じく
  `ADD_SHEETS + k` のような値）を `insert` する。これで #556 m1 の残り（途中への add）も閉じ、上の不変条件（id k は位置 ≥ k）に頼らなくてよくなる。

### m2（Minor）: doc が実装と合わない
- 根拠: `mod.rs:214-218` の `struct_sheet_ids` の doc は「The model does not follow a delete or a mid-book add」のままである。
  `model.rs` の `sheets` の doc（「A permutation of a prefix of the Base sheet positions … Generated Move cases neither add nor delete」）は、
  copy と delete が入った今の中身と合わない。
- 修正案: 「move・copy・delete を追う。途中への add は追わない」に直す。

### n1（nit）: `journal_side_record` の「writer and reader agree」は同じ値を比べている
- 根拠: `rec.structural_sheets = self.struct_sheet_ids.clone()`（`mod.rs:937`）なので、`by_id.rs:150` の 2 つ目の assert は常に真。
  意味のある検査は 1 つ目の `BTreeSet::from([3])` のほう（変異 A で落ちる）。
- 修正案: 2 つ目の assert を消すか、コメントで「同じ写像である」ことの確認だと書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
