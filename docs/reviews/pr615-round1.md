# PR #615 レビュー（Opus, round 1）

対象: perf/xlsx-sheet-state-narrow @ 30cec19859a42e716678f728e65290f514a4636b

## 結論（先に）
Blocker と Major は見つからなかった。`set_sheet_state` が渡す恒等の対応表では、narrow と全部の作り直しの差は
`carry_sheet_state`（context・行 index の引き継ぎ）、census の再利用、shared-string キャッシュの保持の 3 つに限られ、
どれも `verify_narrow` が全フィールド比較している。シートの state を読む派生状態は `SheetEntry::visible` と
`first_visible` だけで、どちらも新しい一覧から読み直される。プローブ（chart sheet をまたぐ first visible の移動、
hidden シートへの書き込み、localSheetId 付きの名前、state 変更後の rename/delete、拒否）でも食い違いは出なかった。
手書き変異 3 つはすべてテストで落ちた。converged: yes。

## 前ラウンドの解消状況
（round 1 なので無し）

## 確かめたこと

- **CI**: head 30cec198 で全ジョブ緑（`test, clippy, codegen --check (Rust 1.99)` を含む）。
- **手元**（`tools/heavy.sh` 経由）: `journal::tests::narrow`、`journal::tests::barrier2`、`journal::tests::views_only`、
  `sheet_state` を含むテストが通過。変異 C の実行で lib 全体（1,228 件、一時プローブ込み）も、変異が落とした 1 件以外は通過。
- **コードを読んで確かめたこと**:
  - `rebuild_narrow` で narrow と全部の作り直しが分かれるのは `carry_sheet_state`、`CensusReuse`（`old_of` 恒等、
    `replaced` = touched = `workbook.xml` と `docProps/app.xml`）、`keep_sst` だけ。`first_visible`・`sheets`・`env`
    （definedName の localSheetId と印刷範囲を含む）・`calc`・`calc_chain` は `Loaded::load` が両方の経路で同じく読む。
    `graph`・registries・`style_sensitive` は両経路で同じく捨てる。`verify_narrow` は sheet list、first visible、
    names、calcPr、calcChain、shared-string（保持時）、census cells と index、残したすべての context と index を
    比べており、比較漏れのある「narrow でだけ変わるフィールド」は見当たらない。`scalar_guard_cache` などの比較対象外の
    フィールドは rebuild が触らず、両経路で同じ。
  - census のどのエントリも state を読まない（`census.rs` の `visible` は `SheetEntry` のフィールドのみ）。
  - `maps_sheets` は恒等写像で part と kind が一致しなければ断り、全部の作り直しに落ちる。`census.block` / `bx_any`
    のときも落ちる。
  - 拒否（`LastVisibleSheet`、`NoSuchSheet`、`structural_guard`）はどれも `Change` を作る前に返るので、
    パッケージ、census、索引、`views_only`、registry のどれにも触れない。PR のテストも bytes とキー集合と
    rebuild カウンタを確認している。
  - `views_only`: `select_tab` は hide のときだけ呼ばれ、その戻り値が `commit_with_views` に直接渡る（#603/#614 と
    同じ）。後続の show（`select_tab` なし）の rebuild で記録が消えるのは全部の作り直しと同じで、安全側（保存で
    replaced 扱いになるだけ）。
  - 新しい first visible の `load_context` が失敗する場合（壊れた hidden シートを表示する等）は、全部の作り直しと
    同じく apply の後に poison する。これは main と同じ挙動で、この PR は変えていない。
  - Journal: `apply_barrier` の `SetSheetState` はシーケンシャル API を呼ぶだけで、Journal 側に state 依存の派生状態は
    ない。生成 oracle（`oracle1.rs`）と `history.rs`（truncate/recover）が既に `SetSheetState` を生成しており、
    CI で通っている。PR の `journal_state_sessions` が Reopen/Rebase の両方で `check_shadow` + `compare` とバイト一致を見る。
- **プローブ**（一時テスト、コミットしていない。`narrow_base` で `VERIFY_NARROW` 有効）: chart sheet を index 1 に
  移動 → Sheet3 に書き込み → Sheet1 を hide（first visible が chart sheet を飛ばして Sheet2 へ）→ `fresh_diff`、
  hidden の Sheet1 と新しい first visible への書き込み → chart sheet を very hidden、Sheet2 を hide、hidden の Sheet2
  への書き込み → Sheet1 を表示、localSheetId=1 の名前を追加 → `fresh_diff`、全部表示 → Sheet3 を hide → rename
  → `fresh_diff` → delete → `fresh_diff`、最後の可視シートの拒否。すべて通過。

## 手書き変異（PR のものとは別）

| 変異 | 結果 |
| --- | --- |
| A: narrow のとき `self.sheets` の `visible` を古い値に戻す（`rebuild_narrow`） | 落ちる（`narrowed_sheet_states_equal_a_fresh_open` ほか narrow の 7 件、`barrier2::c10_sheet_state`、`c13_save_round_trip…`） |
| B: `set_sheet_state` の `select_tab` で隠すシート自身を skip（hidden シートに `tabSelected` が残る） | narrow/barrier2/views_only では生き残るが、crate 全体で `tests/phase3_review1.rs::hide_moves_tab_selected` が落とす |
| C: narrow のとき `views_only.clear()` を飛ばす | 落ちる（`journal::tests::views_only::a_structural_op_after_the_delete_clears_the_set`） |

## 他の open PR との干渉
#616 が `journal/tests/measure.rs` と ADR-0024 の末尾（post-acceptance note）に追記している。後からマージする方は
main の取り込みが要る（衝突は追記同士で機械的）。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
