# PR #450 レビュー（Opus, round 2）

対象: impl/0023-u5-classifier @ 9ec5661e8ebd874e3476f00bce556c7074ac89be
（範囲: round 1 の対象 02493af8 の後の修正コミット 9ec5661e のみ）

## 結論（先に）
Blocker と Major は見つからなかった。converged: yes。
round 1 の m1〜m3・n1・n2 はすべて解消している。新しく入った「ガードを変えない書き込みの後はキャッシュを引き継ぐ」仕組みは、
ランダムな編集列（24,000 操作）で、引き継いだガードとキャッシュ無しで計算し直したガードが一度も食い違わなかった。
判定条件を外す変異 2 つは、このプローブで検出できた。
ただし、そのうち「書き込み先の数式種別が Normal であること」の条件を外す変異は、xlsx の既存テストでは 1 件も落ちない（m1、テストの穴）。

## 前ラウンドの解消状況
- m1: 解消。別ブック（`fork` を含む）、別シート、古い世代（引き継ぎ後の古いスナップショット、`move_sheet` の後も含む）は `InvalidArgument`、census の停止は元のエラー。いずれもプローブで確認。`Error::non_scalar` は削除され、隠し API は ADR の U5 note に名前つきで記録された。
- m2: 解消。`RangeRead::scalar` の doc comment、U5 note、PR 本文に記録された（挙動は変更なし）。
- m3: 解消。oracle に保存されていないガード内の座標と、2 つの矩形（端をまたぐ結合、重なる結合、保存されていない配列の結果セル）が加わった。
- n1: 解消。`RangeCell` の doc に記録された。
- n2: PR 本文の Open questions に記録された（仕様どおり）。

## 確認したこと（挙動で判定）
- **ガードの引き継ぎ（`apply_writes` の `retain_guards`）**: 引き継ぐ条件は次のとおり。
  - 計画の直後から世代が変わっていない
  - キャッシュが計画の直前の世代で検証済み
  - 行列のずれ（`shifted_sheet`）も shared の引き継ぎ（hand-off）も無い
  - 操作はスカラー・通常の数式・消去・スタイルだけで、書き込み先は数式なしか `FKind::Normal`
  - 適用が成功し、census が止まっていない

  これらの条件では、ガードを増やす操作（`ArrayFormula`、`SharedFormula`、`DynamicFormula`、merge、data table）は通らない。
  そのため「範囲が増えたのに古いガードで分類する」危険な方向の誤りは、構造上起きない。
  merge や配列数式を変える操作は、どれも計画の外で `xml_part_mut` を通るので世代が上がる。
  そのため次の書き込みでは `has_current_guards(before_plan)` が成り立たず、キャッシュを引き継がない。
- **ランダムな編集列のプローブ**（コミットしていない統合テスト）:
  - 入力: 2 シート。配列数式、shared の 3 セル、data table、merge を入れた。
  - 操作（19 種）: 数値、通常の数式、配列数式の anchor、`clear_value`、`remove_formula`、
    `merge_preserving_covered_values`、`merge_clearing`、`unmerge`、行列の挿入と削除、`move_sheet`、`write_cells`、
    `set_dynamic_formula`、`clear_static_array_row`、`set_shared_formula`、`set_formula_with_result`、文字列。
    これを混ぜた 40 手を 600 系列実行した（成功した操作 16,158 件）。
  - 照合: 操作の前にキャッシュを温める回数と、操作の後に照合する回数を間引いた。
    これで、温めていないキャッシュのまま次の書き込みが来る順序も試した。
    照合では、全シートの `scalar_guards` と 7×7 座標 × anchor 許可の有無の `read_scalar` を、`fork()`（キャッシュが空）の結果と比べた。
  - 結果: 差は 0 件。
  - 変異 1（Normal の条件を外す）: `clear_static_array_row` の後に古い配列の範囲が残り、差を検出した。
  - 変異 2（`has_current_guards(before_plan)` を実質的に外す）: 数値の書き込みや `write_cells` の後に差を検出した。
  - census が止まる編集は公開 API では作れなかった（`set_dynamic_formula` はこの入力では常に拒否された）。
    読み込み時に census が止まっているブックの場合は、PR のテストのとおり元のエラーを返した。
- **Wasm**:
  - table write は、`write_cells` と `set_formula_with_result` の後にスナップショットを取り直してから次のセルを検査する。
  - 配列数式の follower は、毎回スナップショットを取る。キャッシュを引き継いでいるので計算はしない。
  - 削除された `array_follower_guards` が持っていた古いスナップショットの経路は、もう残っていない。
  - `scalar_guard_contains` は、`excel_formula_fields` と ISO 日付の 2 経路にも入った。
- **性能**（リリース Wasm、Node、`tools/heavy.sh` で build）:
  - 条件: 合成シート（A 列に通常の数式 4,000 件、C:D に結合 2,000 件）で、H1:H4000 に書いた。
    3 回の中央値を、base と head を交互に 2 回ずつ測った。
  - 配列数式: base（615dbc78）112.6 / 103.8 ms、head 105.6 / 98.3 ms。
  - テーブル混在（数値と通常の数式を交互）: base 110.6 / 111.6 ms、head 107.6 / 108.8 ms。
  - PR 本文の「修正後は main と同じく約 100 ms」と一致する。「修正前」のビルドは測っていない。
- **他の PR との干渉**: open の #276（P7d、シートのコピー）も `edit.rs` を変更する。
  #276 のコピー処理が、計画と `apply_writes` の間で世代を上げずに census やマージを変えないかは、#276 の取り込み時に確かめること。

## Findings

### m1（Minor）: Normal の条件の変異が xlsx の既存テストで検出されない
- 根拠: 書き込み先に対する `cell.kind == FKind::Normal` を `true` に変えても、`cargo test -p ooxml-xlsx --all-features` は全件通過した（`read_range`、`phase4` の個別実行も含む）。
  計画で配列の anchor への書き込みが許されるのは、`clear_static_array_row`（`ClearingFormulaGroup::StaticArray`）だけである。
  この変異があると、配列を消した後も古い範囲がガードに残る。
  その結果、`scalar_guards` は古い範囲を返し、Wasm は消えた範囲への書き込みを `NonScalarCell` で拒否する。
  安全側の誤り（拒否が増える）だが、今後操作を足したときに、この条件を守るテストが無い。
- 修正案: `in_place_writes_reuse_ranges_without_revalidating_old_snapshots` に、`clear_static_array_row` の後にガードが消えることを確かめる 1 手を足す。
  スナップショットを温めてから消し、`scalar_guards` から範囲が消えたことを確認する。

### n1（nit）: `GuardRanges::census_blocked` は常に false
- 根拠: census が止まっていれば `scalar_guard_snapshot` は Err を返すので、false 以外の値で作られることがない。
  また `validate_scalar_guards` は、比較の前に census の停止を Err で返す。そのため、このフィールドの比較が効く場面は無い。
- 修正案: フィールドを削除するか、多重防御として残す理由をコメントに書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
