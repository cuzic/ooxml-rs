# PR #904 レビュー（Opus, round 2）

対象: impl/adr0041-move-seq @ 977729c8691efb7987e2c165f6fc8cd009c3cb27

## 結論（先に）
converged: yes。M1 と M2 が直ったことを挙動とテストで確かめた。Minor もすべて片付いている（テストの追加、または ADR の post-acceptance note への記載）。
修正コミット 977729c8 で新しく入った Blocker・Major は無い。残っているのは nit 2 件だけ。

## 前ラウンドの解消状況
- M1: 解消。`move_cells` は、行の中で最初に現れる `c` 以外の子の直前に、移入するセルを全部書き出すようになった。
  `cells_arriving_in_a_row_with_an_ext_list_go_before_it` が通る。変異（`arriving.by_ref().take(0)`）を入れると、このテストが落ちる（手元で確認）。
- M2: 解消。拒否されたとき出力が入力とバイト単位で同一であることを確かめるテストが入った。対象は、クエリテーブル、移動元シートの XX
  （scenarios、dataConsolidate、webPublishItems、ルートと行の中の `mc:AlternateContent`）、L30 `linkedCell`（S を指すもの・D を指すものは拒否、外を指すものは `Ok`）、L48 `cx:f`。
  `scan_sheet` の XX 拒否を消す変異を入れると、`xx_places_on_the_moved_sheet_refuse` が落ちる（手元で確認）。
- m1: ADR の note に、`StructureBlocked`（`note anchor`）で拒否し 0 で止めない、と書かれた。テスト `a_note_whose_default_anchor_would_go_below_zero_refuses` も入っている。解消。
- m2: note に「§ 1.1 の spans は L2 の『セル書き込みと同じ』と読み、触らない」と書かれた。ADR の中の矛盾の解き方として妥当。解消。
- m3: 解消。`overwriting_shared_string_cells_lowers_the_count_only` が、`count` が 2 から 1 に減り、`uniqueCount` が 2 のままであることを確かめる。
- m4: 解消。動的配列が追従するテスト、ハイパーリンクの `location` が変わらないテスト、`Print_Area` が追従し `_FilterDatabase` は変わらないテストが入った。
- m5: 解消。グリッドモデルの照合範囲が A1:J10 に広がり、`s`、ハイパーリンク、メモも照合するようになった。
- m6: L63 について note に書かれた。c20 の記述は PR 本文の問題で、ADR には影響しない。解消扱い。
- nit（L388 の死んだコード）: 削除された。ambiguous な共有数式による拒否は、groups ループ（L629 付近）に一本化された。

## 生き残った変異の判定（`value_move` の `MoveRule::Refuse` 分岐、L30/L48）
同等の変異と判断する。`Planner::add` は、`qualified()` が型付きの lens を持たない要素（`controlPr`、`cx:f`）に出会うと、
`self.blocked(local)` で拒否する。そのため Refuse 分岐を消しても、同じ `StructureBlocked { place: local }` が返り、2 つの経路はテストで区別できない。
挙動はテストで固定されている。将来 `controlPr` などを `elements!` に足すと、守りが Refuse 分岐だけになる点は覚えておく（n1）。

## Findings
### n1（nit）: L30/L48 の X 拒否の守りが二重で、`elements!` に要素を足したとき気づきにくい
- 根拠: 上の判定のとおり。
- 修正案: Refuse 分岐の上に「`Planner::add` も型付きの lens が無い要素で拒否するので二重。`elements!` に `controlPr` や `cx:f` を足すときはこの分岐が唯一の守り」と一行コメントを書く。

### n2（nit）: `a_chart_ex_formula_that_the_move_would_change_refuses` が `StructureBlocked | UnrewritableReference` のどちらでも通る
- 根拠: テストの chartEx part にはリレーションシップが無い。そのため、L48 の場所ではなく完全性スキャンが拒否している可能性がある。拒否されること自体は正しい。
- 修正案: drawing から chartEx へのリレーションシップを張り、`StructureBlocked` に絞る（follow-up でよい）。

## 新しい変更の確認
- 移入セルを先に書き出す処理（`arriving.by_ref()`）は全部を使い切るので、ループの後の残りは空になる。`kept` の数え方も変わらない。局所性の既存テストも通る。
- 削除した L388 の判定は、groups ループの `SharedFormula` 拒否で置き換えられている（`move_range_refusals` の ambiguous のケースが通る）。
- 手元で `--test move_range`（23 件）、`--test move_range_refusals`（14 件）、`--lib move_`（9 件）を回し、すべて通った。CI はレビュー時点でまだ pending。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
