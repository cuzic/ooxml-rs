# PR #548 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-c6i @ 2f0740ea13a4a503244214ac3d925c36d7db39c1

## 結論（先に）
converged: **no**。「table 部品を読む派生状態は表の編集で保たれ、fresh open と等しい」という主張が
`Table::display_name` で崩れる。`add_table` は `SheetContext.tables` に `name` を積むが、`load_context`
（`load_tables`）は `displayName` を読む。C6i 以前はこの保存が Reopen に落ちたので見えなかったが、
今は rebase で context が保たれ、以後の表操作の成否と出力が Reopen と変わる（M1）。
m1/n1 の修正、レジストリのリセット、構造操作・ヘッダー書き込み・重なり拒否などの他の経路は Reopen と一致した。

## 前ラウンドの解消状況
- #546 m1（関係の型だけで comment 部品を保証）: 解消。`named_parts` が content type を照合。`IGNORE_CONTENT_TYPES` 変異は両方の規則テストで落ちる。
- #546 n1（変異スイッチ名）: 解消。`VOUCH_EVERY_OBJECT_PART` に改名、規則テストは画像の保存を見る。

## Findings

### M1（Major）: `name` ≠ `displayName` の表を追加した保存の後、rebase した shadow の `SheetContext` が fresh open と違い、以後の表操作で Rebase が Reopen と違う結果になる
- 根拠: `tables.rs` の `add_table_with_cache_mask` は `TableHeader { name: name.clone(), .. }` を積む。
  `workbook.rs` の `load_tables` は `t.display_name().or(t.name())` を読む。`set_table_style`、
  `set_table_filter_buttons`、`remove_table`、`table_for_row_edit` は `fold(&table.name)` で引く。
  プローブ（oracle の Base、Rebase と Reopen を同じ操作で）:
  1. `AddTable(Table::new(J1:K3).name("Alpha").display_name("Beta"))` → save。
     Rebase: `check_out` が失敗（`context: … name: "Alpha" … != … name: "Beta"`）。Reopen: 一致。
  2. `SetTableStyle("Beta", Medium3, …)`: Reopen では `Ok`、Rebase では `NoSuchTable("Beta")`。
     `SetTableStyle("Alpha", …)`: Reopen では `NoSuchTable`、Rebase では `Ok`。`RemoveTable("Beta")` も同じように逆になる。
  3. 2 回目の save の出力: Reopen は 3729 バイト（表を削除）、Rebase は 4160 バイト（表が残り、スタイルが Medium3）。
     2 回目の save 後も white box は違ったまま。
  `display_name` は公開 builder で、`BarrierCall::AddTable(Table)` で Journal に入る。オラクルの生成器も
  固定ケースも `display_name` を使わないので、fallback の集計にもテストにも現れなかった。
  ADR note の (b)「the edits keep them equal to a fresh load」は、この入力では成り立たない。
- 修正案: `add_table` が積む `TableHeader.name` を `load_tables` と同じ `display_name` にする
  （同じ session 内の不一致もこれで直る）。`table_ops_across_saves_are_rebased` に `name` ≠ `display_name` の追加と、
  その後の display name での style/remove を加え、push を `name` に戻す変異で落ちることを確かめる。
  代わりに、table 部品が再描画された sheet の context を rebase で読み直してもよい。

### m1（Minor）: `a_table_rename_is_rebased` は Journal から届かない経路を試している
- 根拠: `rename_table` / `rename_table_column` は Journal の op でも `public.rs` の API でもない。テストは
  `j.shadow_mut().rename_table(..)` でログの外から shadow を変える（truncate すると消える状態）。rename は
  `rebuild` で context を空にするので、テストは正しく通るが、公開経路の保証にはならない。
  Journal で表の名前が変わる公開経路は、ヘッダーセルの書き込み（列名が変わる）だけで、下のプローブで Reopen と一致した。
- 修正案: テストの doc に「white box のみ。公開経路は無い」と書くか、ヘッダーセル書き込みの固定ケースに置き換える。

## 確認して問題なかったもの（Rebase と Reopen が出力・Ok/Err の両方で一致し、各 save 後の white box も一致。`table_base` の上で）
- sheet 0 に表を追加し、sheet 1 に `header_row(false)` の表を追加 → ヘッダーセルに書き込み（列名の変更、重複列名の拒否、ヘッダー無しの表）
  → 重なる `add_table` の拒否 → `Table1` を削除し、別の sheet に追加（解放された id と名前）→ 構造化参照の数式と totals row 付きの再追加
  → 表の行かその上への `insert_rows` は `StructureBlocked`、表の下へは Ok。
- レジストリ: rebase のたびに `table_high_water=0`、`table_names=None` に戻り、`load_table_names` が出力から読み直す。削除した id は Reopen と同じく再利用される。
- content type: `comments` / `vmlDrawing` / `threadedComment` / `table` の関係が型違いの部品を指しても、その部品は保証されない（安全側の fallback）。
  型が合う部品は、それぞれ正しい関係から保証される。
- 変異 4 つ（`RebaseKeepsTableRegistry`、`VOUCH_EVERY_TABLE_PART`、`NO_TABLE_PARTS`、`IGNORE_CONTENT_TYPES`）: `journal::tests::rebase` 56 件が緑で、各変異テストが通る（落とすことを確認する形）。
- 他の open PR とのファイルの重なり: #491 が `journal/commit.rs`、#276 が `comments/{mod,threads,vml}.rs` に触れる（このPRの変更は可視性と定数だけ。後から入る側で小さな衝突があり得る）。rebase.rs / tables.rs に触れる PR は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
