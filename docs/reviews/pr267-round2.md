# PR #267 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j2c @ 3dec8b04651ca67ef7c71c439f92e78e8979f5c7
（範囲は round 1 以降の変更 `git diff 841bba35 HEAD`）

## 結論（先に）
converged: **no**（Major 1）。コードの修正は正しい。round 1 の M1・m1・nit1・nit2 は挙動で解消を確かめた。
`Package::is_detached` は新しい読み取り専用のメソッドで、既存の挙動を変えない。
ただし、ADR-0024 の編集が C3c note の (b)〜(g)、J2d note の全体、J2c note の (a)(b) と (c) の前半を
**黙って消している**（M1）。C3c の (b)〜(g) はすでに main にある Accepted ADR の記録なので、このままマージすると main から消える。
GitHub Actions が障害中のため CI は確認できていない。下の検証はすべて手元での実行による。

## 前ラウンドの解消状況
- M1（文字列を書いたシートを削除した後の save が `Internal`）: **解消**。round 1 の 2 つの再現（`A3` に文字列 → `del("Sb")` → save、
  `add("Q")` → 文字列 → `del("Q")` → save）は `Ok` を返し、出力は逐次の出力と P が等しい。下のプローブでも save の失敗は 0 件。
- m1（no-op のシート操作が記録され epoch を閉じる）: **解消**。`mv(1,1)`、`mv(0,0)`、`ren("Sc","Sc")` で log の長さ、
  epoch、keys、marks、snapshot、`carried` が変わらない。範囲外の `mv(9,9)` は `Err(Op)` で拒否される。大文字小文字だけの rename は記録される。
  no-op の判定は逐次の `move_sheet`（`from == to`）と `rename_sheet`（解決したシートの現在名 `old == new_name`）と同じ条件。
- nit1: **解消**。`#[cfg_attr(not(test), expect(unused_mut))]` に変わった。
- nit2: **解消**。`input_of` の往復を assert している（dead sheet の op は `StaleHandle`）。

## Findings

### M1（Major）: ADR-0024 の post-acceptance note の大部分が消えている
- 根拠: `git diff 841bba35 HEAD -- docs/adr/0024-xlsx-edit-journal.md` の結果は +6 行・−81 行。
  J2c (c) の「a no-op call … is logged and closes the epoch too (conservative)」を直すつもりの置換が、
  C3c note の (a) の途中にある「A refused call, a no-op call (`move_sheet(i, i)`, …)」から始まり、
  J2c (c) の同じ文で終わる範囲をまるごと置き換えている。その結果、
  - main にある C3c note の (a) の後半と (b)〜(g)（`strips` の座標、`needs_full_calc`、`removes_calc_chain`、`sst_cells_removed`、
    `Deferred` での `plan_strip`、`CalcInputs` の拡張、round 1 の M1/m1、last-record semantics）が消える。
    `git diff origin/main HEAD` でもこの削除が出る。
  - #266 の J2d note（splice・atomicity・echo ends・oracle 11 across epochs）が全体で消える。
    #267 は J2d のコミットを含むので、#266 を先にマージしても、#267 のマージで消える。
  - J2c note の (a)（`OpKind::Sheet` の形）と (b)（id）、(c) の前半が消える。
  - 残った文「A refused call, a no-op call … leaves no trace: not logged, no seq, no epoch, no marks」は C3c の
    `take_structural_calc` の項に付き、その直後に J2c の「A deleted sheet's cells whose formula-ness …」と (d)(e) が続く。
    C3c note の中身として読めてしまう。
- 修正案: ADR ファイルを 841bba35 の版に戻し、そのうえで 2 か所だけ直す。
  (1) J2c (c) の「a no-op call … is logged and closes the epoch too (conservative)」を「runs the sequential validation and leaves no trace
  (not logged, no seq, no epoch, no marks; §9.2; round 1, m1)」に置き換える。
  (2) J2c (e) の末尾に round 1 M1 の記述（`Package::is_detached`、detached な sst は通常の compaction を通る）を足す。
  C3c (a) の「a no-op call … leave `None`」は C3c の記述として正しいので残す。
  `git diff 841bba35 HEAD -- docs/adr/` が、この 2 か所だけを示すことを確かめる。

### m1（Minor）: no-op のシート呼び出しが返す seq が、別の op の seq になる
- 根拠: `append_inner` の no-op 分岐は `Ok(self.next_seq - 1)` を返す（`journal/mod.rs:501`）。
  `num` の後の `mv(1,1)` は `Ok(1)` を返し、これは `num` の seq。最初の呼び出しが no-op なら `Ok(0)`。
  返された seq で `structural_calcs().get(&seq)` を引くと、直前の別の op の record が出る。
  そのためテスト `every_sheet_op_stores_its_record_by_id` は `get(&seq).is_none()` から件数の比較に書き換えられた。
  `append` の doc は「validates it … then logs it」のままで、no-op の戻り値を説明していない。
  `append` は `pub(crate)` で、今のところこの値を使う呼び出し側は無い。
- 修正案: `append` の doc に「記録しない no-op は直前の seq（無ければ 0）を返す。新しい seq ではない」と書く。
  または戻り値を `Option<u64>` などにして区別する（J3 で公開 API にするときに決める、でもよい）。

## 確認して問題が無かったもの
- `Package::is_detached`: `find(name)` と `parts[i].detached` を読むだけで、状態を変えない。存在しない名前は `false`。
  `detached` は registry plan が、元の zip entry と違う tree を stage したとき（`add.rs:1929`）と新しい part に立てるもので、
  `reset_part` が拒否する条件と同じ。呼び出し側は `compact_sst_inner` だけ。`reset_part` 自体は変わっていない。
  docx・pptx のテストは全部通り、python-pptx オラクルも手元で通った（既存の python-pptx 1.0.2 の venv を使った。ネットワークは使っていない）。
- sst が detached になるのは、シート操作が `removed_shared_refs != 0` で `@count` を書き直すとき（Journal では `delete_sheet`）。
  `styles.xml` を stage するシート操作は無いので、`styles.rs` の `reset_part` で同じ問題は起きない。
- detached な sst の compaction: `@count`・`@uniqueCount`・canonical な番号付けを出力から直接確かめた（下のプローブ）。
  Base の `t="s"` セルを持つシートの削除（セッション項目なし、`counted != base.refs`）、両方のシートの削除、
  文字列を書いて削除し、書き戻すケースで、`count` は `t="s"` セルの数、`uniqueCount` は `si` の数、参照されないセッション項目は残らない。
- C4a の `Err ⇒ byte-identical`: 追加した条件は `reset_part` の前にある判定だけで、ここより前に変更する処理は無い。
  detached な part は、以前から `reset_part` が成り立たない場合に通っていた compaction の経路に進む。
  attached な part では条件が変わらないので、m1（round 9）の Base node への戻りは同じ。C4a のテストは全部通る。
- no-op の後の write-back: `A3=9` → no-op（`mv(1,1)`、`ren("Sc","Sc")`、`mv(0,0)`）→ `A3=5` の save は入力とバイト単位で同一（R2）。
  最初の呼び出しが no-op の場合も同じ。
- ランダムプローブ（手元だけ、コミットしない）: Base の sst に 2 項目、2 つのシートに Base の `t="s"` セルを持つブックで 500 ケース。
  シートの add/delete/rename/move、同じ名前への rename、文字列と数値の書き込みを混ぜ、途中で save（178 回）し、最後に rebuild して save した。
  シートの削除は 658 回受理された。Ok/Err の食い違い、save の失敗、P の不一致、rebuild 後の bytes の違い、上の sst の不変条件の違反は 0 件。
- 完了の定義: `cargo test --workspace --all-features`、clippy（`-D warnings`）、`cargo xtask codegen --check` を
  手元で 3dec8b04 に対して実行し、3 つとも通った（テスト 2,246 件、失敗 0）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

マージ順の注意: タイトルは「stacked on #266」だが、base は `main`。#266 を先にマージし、M1 を直してから #267 をマージする。
