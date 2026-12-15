# PR #270 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2e @ 5c185128292942eda80ba4fb43b5ed703e259e82

## 結論（先に）
20k 実行の主張はコード上の実体があり（生成器・比較・skip の範囲）、ledger の J2 行は 6 行を抜き取りで確認して
すべて殺されていた。Blocker/Major は無し。残るのは ADR の oracle 11 本文と実装のずれ（予測式と oracle 4 が P-only の
ケースに掛かっていない）と、sheet op を入れたことによる予測式の緩み、hyperlink 族の rels 行が Type 無制限のまま、の Minor。
converged: yes。

## 前ラウンドの解消状況
round 1 のため無し。PR #257 round 2 m1（`SHEET_RELS_MAY_APPEAR`）は解消を確認（下記「確認したこと」）。

## 確認したこと（findings ではない）
- `oracle1_20k`（`oracle1/twenty_k.rs`）は `case_s()` → `op_s()` で、`STRUCTURAL_OPS` のとき 1/5 が
  `struct_or_sheet_s()`（行列 op 3 : sheet op 1）。`finish_live` で P、両側の `check_side_in`、
  `p_strip_subset_in`、live save = replay save を見る。sensitive 版も同じ `op_s()`。
- `history_across_structural_20k`（`history/across.rs`）は 4 variant、`Struct`/`Splice` を F に含み、
  epoch 内（`spanning == 0 && strict`）はバイト一致、それ以外は P のみ。skip は `!strict`（variant 4）かつ
  `group_storage_difference` のときだけ（J1g と同じ関数・同じテスト `only_group_storage_refusal_differences_are_skipped`）。
- 作者のテスト側の変更 2 件:
  - `ledger.rs::generated_kills` を `case_s` → `keyed_case_s`。旧生成器に戻して実行すると
    `R3HandoffSeeded` が 150 件中 0 で落ちる（sheet op で stream がずれ、keyed op の密度が下がった）。
    R3 の 2 変異は keyed 規則で、keyed 生成器でも殺される。`R1SkipGroup == 0` の主張も keyed 上で維持。弱化ではない。
  - `view.rs::check_dimension` の part 名を index 由来から registry 由来へ。sheet op 後の part 名に追従しただけで、
    比較内容は同じ。弱化ではない。
- ledger 抜き取り（変異フックを `false &&` で無効化し、名指しの殺しテストが落ちることを確認）:
  `ChainKept`、`StructuralStripsDropped`、`CalcDropped`（+ `the_generated_structural_cases_kill_the_common_mutants`）、
  `OwnSheetOnly`（行列版と sheet op 版の 2 テスト）、`ReuseDeadId`、`PerStepRewrite`。7 テストすべて落ちた。
- #257 m1: IMAGES の行を `rels_may_appear(&[])`（旧行と同義）に戻すと
  `locality_accepts_the_part_writing_ops` が history.rs:1131 で落ちる。負テストは有効。
- 実行（release）: `--lib journal` 413 pass / 1 fail、`OOXML_J2B_CASES=2000 oracle1_with_structural_ops` pass（94 s）。
  失敗は `barrier::mutant_replay_canonical_range_is_killed`（release でのみ "ReplayCanonical survived"）。
  origin/main でも release で同じく落ちるので、この PR 由来ではない（debug では CI 緑）。別件として記録だけする。

## Findings

### m1（Minor）: oracle 11 across structural ops は P-only のケースで oracle 1 の予測式を見ていない
- 根拠: ADR oracle 11 は spanning ブロックを「P-equal **and meets oracle 1's predicates**」と書く。
  `across.rs::check` は P とバイトだけで、`check_side_in` も `Pair` も通らない。P はキャッシュ（`Val::Cache`）と
  `dimension` を除外するので、spanning で bytes が違う約 2,100 件（6,074 − 3,957）では、L 側の stale cache や
  `dimension` の誤りが検出されない。epoch 内のバイト一致ケースも、F 自体の予測式は誰も見ていない。
  ADR 本文の「The test asserts bytes for the first kind and P for the second」とは合っているので Minor とする。
  J2e の note (b) は oracle 4 の省略だけを書き、予測式の省略を書いていない。
- 修正案: L（と F）を oracle 1 の `Pair` で流して `finish` の予測式を掛けるか、それが重ければ note (b)/(e) に
  「oracle 1 の予測式は across harness では掛けない（P のみ）」と明記して J3 に送る。

### m2（Minor）: oracle 4 が構造 op をまたいで走っていない
- 根拠: Delivery item 2 は「oracles 1 and 11 with structural ops ... oracle 6」で oracle 4 を挙げず、oracle 11 の
  across 段落もバイトと P だけを主張する。一方 oracle 11 冒頭は「also equal P, oracle 1's predicates and oracle 4's
  locality」。§9.1 では構造 op の行は「each structural ... op」で広く、価値は限定的。note (b) と (e) で延期を明記済み。
  J2 受け入れの要件ではないと判断し Minor。
- 修正案: J3 の follow-up として残す（現状の記載で可）。

### m3（Minor）: sheet op（no-op の rename を含む）がケース全体の予測式を緩める
- 根拠: `mod.rs:667` `rec.structural_ops = ... || !self.sheet_accepted.is_empty()`。`sheet_accepted` には
  log に何も残らない no-op rename も入る（`step` で `rs.is_ok()` だけを見る）。`structural_ops` が立つと
  predicates.rs:849 の formula text 比較と :884 の「どのセルも違わないのに `dimension` が Base と違う」検査が
  ケース全体で外れる。rename の formula text 書き換えは今回 `Doc::unrenamed` で吸収しているので、rename だけの
  ケースまで緩める必要は無い。
- 修正案: `structural_ops` は行列 op と、log に残った add/delete だけで立てる（rename は `unrenamed` に任せる）。

### m4（Minor）: hyperlink 族の sheet rels 作成行が Type 無制限のまま
- 根拠: allowed.rs:479 `Allowed { part: Part::SheetRels, path: "Relationship", kind: Kind::Create, only: &[] }`
  （外部リンクの hyperlink op）。#257 m1 と同じ種類の穴で、hyperlink op の下で drawing 等の rel が現れても通る。
- 修正案: `rels_may_appear(T_HYPERLINK)` にし、同じ形の負テストを足す。

### n1（nit）: J2 acceptance note に oracle 6 の状況が無い
- Delivery item 2 は oracle 6 を挙げる。J2a の `structural.rs` に生成テストがあるので、note に一行で指す。

### n2（nit）: `Doc::unrenamed` は `Name!` の部分文字列置換
- 現在の fixture と `SHEET_NAMES` では衝突しないが、`xName!` のような名前の後方一致で誤置換しうる。
  関数コメントに前提を書くか、トークン境界を見る。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 2）
