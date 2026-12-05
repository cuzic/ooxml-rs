# PR #513 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3e-c @ ee32e5d909a77ae969cb9751baf7b8365f90e120

## 結論（先に）
converged: yes。20,000 件の実行は、各 oracle が定める生成器、保存、比較、件数で実際に回せる形になっている。
2,000 件の再実行（下記）も通り、所要時間は記録と整合する。新しい `dimension` の上限は効く（1 列広げる変異は、この節があれば
生成された oracle 1 で落ち、無ければ生き残る）。誤検出もない。ledger の 5 行を抜き取り検査し、すべて kill された。
`truncate.rs` はコメントだけの変更。指摘は、acceptance note の正確さに関する Minor 3 件と nit 2 件。

## 前ラウンドの解消状況
初回ラウンド。引き継いだ follow-up の状況:
- #439 m1/m2: `LINES` と `KeepsEndsAboveT` のコメントは正しい。n1: guard の除去は正しい（`cut = at + 1 > commit_mark`）。n2: テスト本体が変異名を挙げているかの検査を追加し、その限界も記載した。
- #322 m1: note を更新した。m2: XF 3（numFmt 14）では `CELL("format")` が "G" から日付コードに変わる。`LEN(B1)` 経由で C1 も変わる。
- #336 m2/n1: 限界として記録した。#510 nit: 下記のとおり効いている。
- #430 の許容の撤去: `steps_of` はほかのどの panic も握りつぶさなくなった。弱まった点はない。

## 検証したこと
- 実行（release, `--all-features`, ee32e5d9）: `oracle8_20k`（`OOXML_J3_CASES=2000`）61 s 成功、`oracle14_structural_2k`
  （`OOXML_J3_CASES=2000`）72 s 成功、`bisimulation_after_a_save_with_structural_ops`（`OOXML_J3C_CASES=2000`）51 s 成功、
  `sequential_equals_shadow` と `oracle1_with_structural_ops`（`OOXML_J0_CASES`/`OOXML_J2B_CASES=2000`）成功。
  1 件あたりの時間は note の 20k の所要時間と整合する。
- 変異（自分で入れたもの。コミットしない）: `canonical::grown_dimension` で `grown != range` のとき `grown.last.col += 1`。
  この PR の `predicates.rs` では、生成された oracle 1（`sequential_equals_shadow`、`oracle1_with_structural_ops`、
  `oracle1_with_chart_sheets`、`oracle1_with_structural_chart_sheets` など）が "is larger than the Base's … grown by the changed set" で落ちる。
  main の `predicates.rs` では生成されたテストはすべて生き残り、2 つの固定ケースだけが落ちる。
- ledger の抜き取り（スイッチをソース上で無効にし、指定のテストを実行）: `BelowMark`、`RollsBackIdCounter`、`FastKeepsKeys`、
  `FastNoGenerationBump`、`FastSkipsOneRestore`（後ろ 2 つは 1 つずつ確認）。5 件とも、指定のテストが「… survives」で落ちる。
- issue: #430・#454 は closed、#442・#464 は open。#464 にはシードのコメントがある。

## Findings
### m1（Minor）: oracle 14 の 20k 実行は #430 の skip を残したまま回したが、note はそれを書いていない
- 根拠: 20k の実行は 8f04533c で行った。このコミットの `oracle14()` は、`ArrayResultCell`/`TableRange` の panic をまだ
  `driver_panics` として数えて skip する。`oracle14_2k`/`oracle14_structural_2k` は `Counts` を捨てるので、skip された件数は見えない。
  skip を外した後は 2,000 件しか回していない。同じ case_s の driver で回した oracle 1 の 20k（許容なし）が通っているので、
  実害はおそらく無い。
- 修正案: (a) に「oracle 14 の 20k は ee32e5d9 で外した skip を残した状態で回った（件数は報告されない）。skip なしでは 2,000 件」と書く。
  または ee32e5d9 で keyed/structural を 20k で回し直す。

### m2（Minor）: ledger の要約が表と合わず、J3e-a の oracle 13 変異は J3 の ledger に無い
- 根拠: note は「every J3 mutant (14 `TruncMutant`, four `SaveMutant`, `OldCacheKey`, `NoReopen`, dropped-L2) … 21 tests」と書く。
  `ROWS` は 23 行（ほかに `Hook::DropSeenRow` と `Hook::OnlyCellXfsMark`）で、テストは 16 個。
  J3e-a で oracle 13 用に足した `SaveMutant`（`StaleRemovedSheetIds`、`DirtyNonSheetParts`、`StaleCensusPosition`、`StaleGraphEdge`、
  `StaleSstLookup`、`ReversedSheetIds`）は `bisim.rs` でしか参照されず、`ledger_j3.rs` に行が無い。
- 修正案: 足りない行を追加するか、文言を狭める。件数は「23 行、16 テスト」と書く。

### m3（Minor）: dimension の上限の範囲が note の記述より狭い
- 根拠: 上限は `rec.structural_ops || rec.loosened_sheets.contains(&i)` のとき飛ばされる。`structural_ops` はケース全体のフラグ
  （`predicates.rs:121`）。そのため構造操作を 1 つでも含むケースでは、どのシートも検査されない。note には
  「not checked on a sheet a structural or sheet op affected」とある。
- 修正案: 文言を「any case with a structural op, or a sheet a sheet op affected」に直す（シートごとに絞るのは任意）。

### n1（nit）: numFmt 14 に対する `CELL("format")` は Excel では "D4" で、"D1" ではない
- 根拠: `sheets.rs` のコメントと ADR の note。テストの結論は変わらない（どちらも "G" と違う）。

### n2（nit）: `oracle1_with_structural_chart_sheets` は単独では 20k を回していない
- 根拠: 本体と生成器は `oracle1_with_structural_ops` と同じなので、20k の実行は実質的にこちらも覆う。ただ note の書き方は、
  このテスト自体を回したように読める。oracle 1 の実行に使った環境変数（`OOXML_J1_CASES`、`OOXML_J2B_CASES`）も書かれていない。

## 他の PR との干渉
main は #509（23653d34: `edit.rs`、`tables.rs`、`worksheet.rs`）だけ進んだ。journal、この PR のファイル、
生成物、CI のいずれにも触れていないので、2026-12-04 の着地規則では再マージは要らない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）
