# PR #644 レビュー（Opus, round 1）

対象: impl/xlsx-rev-memos-g3 @ 8e69bd62

## 結論（先に）
古いメモを返す経路（Blocker）は見つからなかった。M5・M8・M10・M12 のキーは、core が内容を変える
すべての経路で変わる（`Package::changed`・`apply`・`rebase_after_save` の `touch`、apply_rebase の token 更新）。
ただし M6 の検査は、狭めた再構築に `Narrow` を渡す 4 か所のうち 2 か所（`rename_table`/`rename_table_column` と
`add_chart_sheet`）で空の `revs_before` を受け取り、何も検査しない（M1）。ADR-0033 R1 はこの検査に依るので、
抜けが黙って通る作りのままにしない。converged: no。

## 前ラウンドの解消状況
初回（ADR レビュー m3・m4 は下の「確認したこと」で確かめた）。

## Findings

### M1（Major）: M6 の検査が `rename_table` と `add_chart_sheet` で空になる（ADR §5 M6 の規則が一部の op で働かない）
- 根拠: `revs_before` を入れるのは `finish`（`sheet_ops/mod.rs:900`）と `apply_writes_with_insertion` だけ。
  `commit_table_rename`（`table_rename.rs:276`）は `Change { narrow, touched, ..Change::default() }` を
  `rebuild_keeping_narrow` に直接渡し、chart sheet の `add_sheet` 経路（`mod.rs:1180–1186`）も `finish` を通らない。
  どちらも `revs_before` が空の `HashMap` なので、`check_touched` のループは 1 回も回らない。
  手書き変異: `commit_table_rename` の `touched` から `change.docs` を抜く（census シートを staged しながら
  touched に入れない、#603 m1 の形）。tables/keep の 15 テストが落ちるが、全部 `verify_narrow`
  （`workbook.rs:675`）で落ちており、`not in \`touched\`` の panic は 0 件。同じ変異に
  `#[cfg(test)] revs_before: self.census_revs()` を足すと、`a_table_rename_takes_the_narrowed_rebuild_once` が
  `a census sheet changed by the op is not in \`touched\`: xl/worksheets/sheet1.xml (Original(..) -> Edited(91))`
  で落ちる。変異なしでその 1 行を足しても tables/keep の 161 テストは通る（誤検出なし）。
  今は `verify_narrow` が census の差として拾うので製品の誤りではないが、検査が拾うべき「census に効かない変更」
  （#603 m1 の `tabSelected`）や、ADR-0033 R1 が新しく足す狭めた経路では、`before` を入れ忘れても黙って通る。
  PR 本文と note の「No existing op failed it」は、検査が回っていない op を含んでいる。
- 修正案: `commit_table_rename` と chart sheet 経路でも op の開始時に `census_revs()` を取る。さらに
  `revs_before` を `Option` にして、`VERIFY_NARROW` 下で `narrow` が `Some` なのに `before` が無ければ panic する
  （入れ忘れを黙らせない）。`the_touched_check_fails_…` に `rename_table` の形（`touched` から docs を落とす
  テスト用の切り替え）を 1 つ足す。

### m1（Minor）: note の「core rebase は木を保つ」は誤り（`is_detached` の条件の理由づけが違う）
- 根拠: `XmlDocument::apply_rebase`（core `xml/node/rebase.rs:395`）は dirty な木で `self.token = DocToken::new()`
  にする（"The tree's identity changes"）。views-only の木は `tabSelected` で必ず dirty。プローブ
  （delete → `to_bytes_rebasable_against` → `rebase_after_save`）で `tree_id` は変わった（`same_tree=false`）。
  §5 の「the core rebase replaces it」は正しく、note の G3 の 1 つ目の小項目と `views_only.rs:255` のコメントが逆。
  手書き変異 `views_only_original` から `is_detached` を外す: views_only/tab_color/narrow の 49 テストは全部通る
  （製品側の呼び出しは `replaced` で `is_detached` と組で使うので、等価変異）。
- 修正案: note とコメントを「rebase は木の identity を変える（dirty な木）。`is_detached` は保険」に直す。

### m2（Minor）: M8 のキーの relationships 側を押さえるテストが無い
- 根拠: 手書き変異で `rels_rev` を常に `None` にしても shared_string/sst/strings の 60 テストは通る。
  sst の関係だけを付け替える API は今は無いので到達は難しいが、キーの半分が無検査。
- 修正案: `Package` 直で workbook rels の sst 関係を別の sst part に付け替え（または削除し）、
  `shared_string_items` が新しい part を読む（または `None`）テストを 1 つ足す。

### n1（nit）: note の M10 の `state_diff` の説明がコードと違う
- note は「compares whether a current parked registry exists」、コードは現在の parked を相手側の activation の
  `lookup_dump` と比べる（PR 本文の説明が正しい）。note を直す。

### n2（nit）: 性能表の範囲
- `structural_ops_cost` は sheet-list op と `rename_table` に絞っているが、G3 が足す既知のコスト（M12: セル書き込みの
  後の `add_table` が table part を読み直す）は測っていない。ADR が受け入れたコストなので数字は要らないが、
  note に「測っていない」と 1 行書く。数字の読み方（n=3、2 交互、負荷 8.1→5.1、±10% 内）と S2 の
  231/182 ms → 0.6 ms（毎回の index 再構築が消えた分）は妥当。

## 確認したこと（指摘なし）
- M5: 木の同一性はレンズ編集で保たれ、`apply` の staged/edit、fork（clone）、dirty な木の rebase で変わる。
  `xml_part_mut` で views-only の木を編集しても token は同じだが、それは census が追う編集で、以前も
  セル書き込みは記録を消していなかった。再構築が記録を消さなくなった分は、census が全体再構築では木を読み直し、
  狭めた再構築では動かすだけなので木と合う。`tab_color.rs` の 0→1 は「編集扱いが増える」向きで、
  `VERIFY_VIEWS_ONLY` が census を scan と比べる。正しい向き。
- M8: sst の内容は `xml_part_mut`/`set_part`/`apply`/`release_part`/rebase のどれでも `PartRev` が変わるか
  `parsed_part` が `None` になる。sst の削除は `part_rev == None` で外れ、追加は未キャッシュ（`None` は保存しない）。
  `Original(sid)` に戻った木は元の parse と同じ子の並び。
- M10/M12: `generation` は package ごとの値で fork がコピーし、`self.pkg` の差し替えは `rebuild_from_package`
  （workbook ごと置き換え、メモは `None`）だけ。rebase は `touch` するので保存後に parked/table_names は外れる
  （`commit.rs` の消した clear の代わり）。`add_table` の書き込みは apply の中で古い generation のメモに入るので、
  次の読み込みで読み直すだけ（安全側）。`table_high_water = 0` と再読み込みの組は以前と同じ。
- `state_diff`: parked は「存在の一致」から「現在のものは activation と一致」に強くなった。table_names は両側を
  読み込んでから名前を比べるので、generation が同じのに古い名前を持つ不具合は拾える。検出力は下がっていない。
- M6 のテスト用 op（`stage_out_of_touched`）は `finish` を通る経路の検査の正負を確かめるには妥当。M1 の 2 経路は
  通らない。
- CI: `test, clippy, codegen --check` はこのレビュー時点で pending（他は緑）。oracle は PR 本文の 2,000 ケースの結果を読んだ。
- 干渉: 同じファイルに触る open PR は無い（#497 docx、#196 ADR）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）
