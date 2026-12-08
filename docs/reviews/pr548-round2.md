# PR #548 レビュー（Opus, round 2）

対象: perf/xlsx-ej-rebase-c6i @ f0b234f266e9f93be8ae5a63a44b67ca7f373b93（差分 2f0740ea..f0b234f2、レビューファイルを除く）

## 結論（先に）
converged: **yes**。M1 は `add_table` が display name を積むことで直り、順次の `Workbook`、Journal の Rebase、Reopen、
保存したファイルの fresh open の 4 つが、表の style と remove の成否と出力で一致した。
white box の `compare` に穴は無い。round 1 で M1 が見えなかったのは、生成器も固定ケースも `display_name` を使わなかったから。
`predicates.rs` を緩めた変更は ADR §7.2 の dimension 規則（変更した集合だけ広げる）どおりで、バグを隠していない。
残るのは Minor 1 件。新しい生成器の腕は既定のケース数ではほとんど働いていない。

## 前ラウンドの解消状況
- M1: 解消。プローブ（下記）で 4 つの経路が一致した。固定ケース `a_table_is_keyed_by_its_display_name_across_saves` と変異 `mutant_table_cached_by_name_is_killed` も通る。
- m1: 解消。`a_header_cell_write_that_renames_a_column_is_rebased` は `run_ops` だけを使う（公開の Journal 経路で、`shadow_mut` は使わない）。3 回の保存がすべて rebase され、Reopen とバイト単位で一致する。
  （nit: doc の「structured references to it follow」は確かめていない。数式が参照するのは Column2 で、名前が変わるのは Column1。）

## 確認項目
1. **M1、順次の経路**（`tests/` に置いた一時プローブ。コミットしない）: `name("Alpha").display_name("Beta")` を追加 →
   `set_table_style` / `remove_table` を `Alpha` `alpha` `Beta` `BETA` で呼び、同じ session と、保存したファイルの fresh open とで比べた。
   成否は 8 通りすべて一致した（display name なら大文字小文字を問わず Ok、name なら `NoSuchTable`）。
   `Err` の後の出力は追加後の保存とバイト単位で同一。style の出力もバイト単位で同一。
   remove の出力だけは空の rels の直列化（`<Relationships/>` と `<Relationships></Relationships>`）が違うが、
   これは display name を付けない表でも同じで、このPRとは関係ない（既存の差）。
   Journal の Rebase と Reopen は作者の固定ケースが比べており、通る。
   名前を使う他の場所: `table_names` のレジストリは `name` と `displayName` の両方を登録する（`tables.rs` の `table_names`）。
   そのため、相手の name か display name と衝突する 2 つ目の表は、どちらの向きでも `NameInUse` で拒否される。
   構造化参照の数式は検証しない（テキストだけ）。`TableOverlap` / `TableHeaderCell` のエラーメッセージは表を display name で示すようになった。
   公開 API の挙動変更として、同じ session で name を渡していた呼び出し側は `NoSuchTable` を受けるようになった。
   これは fresh open と同じ挙動で、PR 本文に既存バグの修正として書かれている。受け入れる。
2. **compare に穴は無い**: `workbook/state_diff.rs` は `contexts`、`table_high_water`、`table_names` を比べる（`table_names` は片方が未読込なら読み込む）。
   round 1 のプローブは、追加後の保存直後に `check_out` でこれを捕まえていた（`context … "Alpha" != "Beta"`）。
   M1 を逃したのは入力側で、生成器と固定ケースが `display_name` を使っていなかった。
3. **predicates.rs**: 緩めたのは順次側だけで、構造操作がある場合に限り、Base にあって出力で変わっていない target を除く。
   Journal 側の規則（Base と違う target だけ）とすでに同じ形で、同じ安定座標のキー（`base.content`、`cell_differs`）を使う。
   書き手は、変更した集合の分だけ dimension を広げる（ADR-0024 §7.2 step 4）。表のヘッダーセルが既存の文字列を再利用するときは
   セルを書かないので、Base の時点ですでに古かった dimension（D1 が A1:C5 の外）はそのまま残る。
   fresh open は dimension を再計算せず、読んだまま使う。dimension は Excel にとってヒントにすぎない。
   緩めた結果は、出力が満たすべき条件を正しく表しており、`add_table` の dimension 処理のバグを隠してはいない。
   固定ケース `a_table_after_a_column_insert_is_inside_the_dimension` は通る。
4. m1: 上記のとおり公開経路を通る。
5. 生成器の腕: 下の m1。
- テスト: `cargo test -p ooxml-xlsx --lib journal::`（debug、既定のケース数。oracle 12/12s と 13/13s を含む）は 651 passed / 0 failed。
- CI: Rust ジョブ（test/clippy/codegen）はレビュー時点で pending。それ以外は全緑。

## Findings

### m1（Minor）: display name の生成器の腕は、既定のケース数では M1 の変異をほとんど落とさない
- 根拠: 一時プローブで `TestRunner::deterministic()` を使い、既定のケース数で `CACHE_TABLE_NAME_NOT_DISPLAY_NAME` を立てて `drive(..).finish_live()` を回した。
  `case_s`（256 件）のうち `r >= 6` の表の op を含むケースは 9 件、変異を落としたのは 0 件。
  `structural_case_s`（500 件）では 1 件が含み、その 1 件が落とした。
  `BGen::Table` は `op_s` の中で頻度が低い（Barrier 14 のうち bgen2 が 27/67、その中で Table が 5/27）。
  変異を落とすには、表を追加してから保存し、さらに display name で呼ぶという並びが要るため、ランダムな列ではまず起きない。
  M1 を守っているのは、事実上、固定ケースと変異テストだけ。
- 修正案: 生成器の腕は残し、`a_mixed_sequence_accepts_every_removal_and_edit_kind` のような固定列に、
  display name 付きの add → save → display name での style/remove を加える。
  あるいは、変異が生成ケースで N 回以上落ちることを assert する（chart の stale-cache 変異の `killed >= 5` と同じ形）。
  PR 本文の「display-name generator arm」は、カバレッジを主張する書き方を弱める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
