# PR #644 レビュー（Opus, round 2）

対象: impl/xlsx-rev-memos-g3 @ 0447ba23

## 結論（先に）
round 1 の M1 は塞がった。狭めた再構築に `Narrow` が渡る経路は `rebuild_keeping_narrow` の 3 か所
（`finish`・chart sheet・`commit_table_rename`）と `apply_writes_with_insertion` の 1 か所で、全部が op の
パッケージ変更より前に census の revision を取る。入れ忘れは `VERIFY_NARROW` 下で panic することを変異で確かめた。
本番ビルドの挙動と費用は変わらない。main の取り込み（#642）に意味上の衝突は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`revs_before: Option<CensusRevs>`、`check_touched` は `None` で panic（`workbook.rs:659`）。
  `commit_table_rename`（`table_rename.rs:284`）と chart sheet 経路（`sheet_ops/mod.rs:1189`）が
  `Some(census_revs())` を取る。下の変異 A・B で、検査が 2 経路で実際に回ることを確かめた。
- m1: 解消。note・`views_only_original` の doc・`views_only.rs` のコメントが「dirty な木の rebase は identity を変える。
  `is_detached` は保険」になった。
- m2: 解消。`item_index_follows_the_workbook_relationships` が rels 側のキーを押さえる。
- n1・n2: 解消（note の `state_diff` の説明、M12 のコストは未計測の 1 行）。

## Findings
### n1（nit）: note の「the start of `commit_table_rename` / `add_sheet`'s chart-sheet branch」は厳密には開始ではない
- 根拠: `commit_table_rename` は `stage_shared_string_count` の後、chart sheet 経路は `stage_sheet_insertion` と
  plan への staging の後に revision を取る。どちらもパッケージを変えない（`add_sheet` と `rename_table` の本体に
  `xml_part_mut`/`set_part`/`apply` の直呼びは無い）ので検査の強さは同じ。
- 修正案: 「before the op's apply」と書くか、そのままでよい（follow-up 不要）。

## 確認したこと（指摘なし）
- **経路の列挙**: `git grep` で `Narrow {` は `sheet_ops/mod.rs:811`（`rebuild_keeping_narrow`）と `edit.rs:1380`
  （`before: Some(..)`、round 1 から変わらず）の 2 つだけ。`rebuild_keeping_narrow(.., Some(&change))` の呼び出しは
  `finish`（`mod.rs:918`）、chart sheet（`mod.rs:1196`）、`commit_table_rename`（`table_rename.rs:296`）の 3 つ。
  `Change::narrow` を `Some` にする所（`mod.rs:595/988/1181/1378/1490/1544/1680/2186`、`name_edit.rs:54`、
  `table_rename.rs:281`）は、chart sheet と rename を除き全部 `commit`→`finish` を通る（`name_edit` は
  `commit` に渡る）。`rebuild_keeping`（`None`）は narrow を作らないので検査対象外で正しい。
- **本番ビルド**: `revs_before`・`Narrow::before`・`check_touched` はすべて `#[cfg(test)]`。本番に残るのは
  `table_rename.rs` の `#[cfg(not(test))] let docs_untouched = false;` と `.filter(|_| !docs_untouched)` だけで、
  定数の畳み込みで消える。`census_revs()` は本番で呼ばれない（費用増なし）。
- **テスト用スイッチの置き方**: `commit_with_views` の `takes_detached`（`mutant_hooks`）と同じ
  `cfg(test)`/`cfg(not(test))` の組で、既存の作法に沿う。`NARROW_MUTANT.get()` と他所の
  `.with(Cell::get)` の書き分けは好みの範囲。
- **#642 の取り込み**: 衝突なしの merge（remerge-diff 空）。入ったのは `Journal` の公開メソッド
  （既存の `OpKind` に流すだけ）と `tab_color_rgb` の切り出しで、新しい再構築経路や memo の読み書きは無い。
- **CI**: head 0447ba23 で全ジョブ緑（`test, clippy, codegen --check` 54m24s を含む）。

## 手書き変異（PR と別、コミットしない）
- A: chart sheet 経路の `change.revs_before = Some(self.census_revs())` を消す。`chart_sheet` を含むテストが
  21 件落ち、理由は `a narrowed rebuild without the census revisions before the op (M6's check cannot run)`
  （`a_chart_sheet_is_a_sheet_op` で確認）。`None ⇒ panic` の guard は生きている。
- B: `Change::stage` が `docs` を `touched` に入れない（`self.touched.extend(self.bytes.keys().cloned())`）。
  `--lib chart_sheet` で 4 件落ち（`a_chart_sheet_is_a_sheet_op`、
  `a_chart_sheet_that_strips_string_caches_leaves_the_counts_of_a_fresh_open`、
  `a_column_delete_after_a_chart_sheet_keeps_the_strict_chart_allowance`、`oracle1_with_structural_chart_sheets`）、
  panic はすべて `a census sheet changed by the op is not in \`touched\``。round 1 で空振りしていた chart sheet 経路で
  検査そのものが変異を殺す。
- 付記（この PR の外）: `cargo test -p ooxml-xlsx --lib` を `--all-features` なしで回すと
  `journal/tests/{names,tab_color}.rs` の `inject_apply_failure` が見つからずコンパイルできない。main 由来で、
  完了の定義は `--all-features` なので影響なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
