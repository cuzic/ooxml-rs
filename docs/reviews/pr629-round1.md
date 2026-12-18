# PR #629 レビュー（Opus, round 1）

対象: impl/xlsx-drop-reopen-r2 @ 70a4c70025b5403e7f8695e497cb36e757c5dedb

## 結論（先に）
Blocker・Major は無い。保存の失敗（core の decline、vouched/full の rebase 失敗、counts・refresh の失敗）は
すべて `save_inner` の `Err` → `recover` に流れ、Base・log・commit mark は publish（swap）前なので変わらない。
§4 の「reopen が最初に出すエラー」は metadata open が先に決め、`PartTooLarge` は metadata 検査の後、`Keep` は
検査しない（ADR-0024 §4.5 と ADR-0029 §0 decision 4 に整合）。テストの穴が Minor 3 件。converged: yes。

## 前ラウンドの解消状況
初回（ADR-0029 round 3 の m1・n2 は ADR 本文で反映済みを確認。PR #623 n1/n2 は `SstCountsFail`・`FullRebuildFails` で入った）。

## 確認したこと
- **失敗後の状態（重点 1）**: decline は `to_bytes_rebasable_against` の直後、`try_rebase` の `?` は `publish` の前。
  `publish` 以外に `self` の Base・counts・memo・records を書く所は無い（`style_scan`/`sst_scan` は step 2 で
  take 済みで、失敗時は None のまま。次の save が全 part を読むだけ）。プローブ（コミットしない）:
  Strict の decline の後に op を append して save → `saved(base, ops+A2)` と一致。`FORCE_FULL` 下で同じ手順 →
  `same_as_fresh` 一致。`decline.rs` の `unchanged` が replay 後の shadow を oracle 13 の `compare` で見ている。
- **§4 のエラー（重点 2）**: `declined_error` は metadata open の `Err` を優先し、通れば `PartTooLarge`/`SpanLimit`
  → `PartTooLarge { part, limit: max_part_bytes }`、他は `Malformed`。表の全行と一致。core は
  `too_large` をループで記録して Strict の後に decline（変異 M3 で順序テストが落ちることを確認）。
  `Keep` を検査しないのは §0 decision 4 / §4.5 の「accepted Journal always saves」の例外範囲と一致
  （`a_copied_part_over_max_part_bytes_still_saves` と core の `PartLimitOnKeep`）。
- **削除テストの対応表（重点 3）**: main との diff で消えた関数 27 個を抽出し、PR 本文の表・改名リストと全件照合した。
  漏れは無い。ただし下の m2。
- **`sst` count だけ full で成功（重点 4）**: `sst_counts_after_compaction` の失敗は `xml_part` の読み取りか root が
  `sst` でないことだけで、どちらも R4 からの近道が使えないという意味。full 経路の `base_counts_and_memo` は同じ
  part を open と同じく読み直すので、本当に読めない part なら full 側で `Err` になる。バグを隠す経路ではない。
  他の失敗（rebase 後の state 不整合）とは性質が違い、区別は妥当。
- **衝突解消（重点 5）**: `git show --remerge-diff b2aa4eca` は `xml/mutant.rs` の末尾に両側の variant を並べただけ。
  `package/rebase.rs` の #624 側の変更（`chunked::write_fresh`）は自動マージで、`file.size()` は展開後サイズのまま。
- CI: `b2aa4eca` は緑（PR 本文）。`70a4c700` は docs のみで、レビュー時点で実行中。

## 手書き変異（PR と別、コミットしない）
| 変異 | 結果 |
| --- | --- |
| M1 core: 書いた part の検査 `> max_part_bytes` → `>=` | **生存**（core 全テスト緑） → m1 |
| M2 core: `rebase_after_save` の `part.name_targets.take()` を削除 | **生存** → m3 |
| M3 core: `PartTooLarge` の decline を metadata 検査より前に移す | 殺された（`a_written_part_over_the_limit_declines_after_the_metadata_checks`） |
| M4 xlsx: `if defer \|\| full { new_memo = rebased_memo }` → `if full` | 殺された（journal::tests の decline/rebase/style_scan/sst_scan/commit で 13 件失敗） |

## Findings
### m1（Minor）: core の part 上限の境界（ちょうど `max_part_bytes`）にテストが無い
- 根拠: M1（`>` → `>=`）が core の全テストで生存。reopen の `read_original_with_limit` は `declared > limit` で拒否するので、
  `>=` は reopen が開ける出力の保存を拒否する（安全側の過剰拒否）。
- 修正案: core テストに「書いた part がちょうど `max_part_bytes` なら rebase は `Ok`、+1 で `PartTooLarge`」を足す。

### m2（Minor）: oracle 13 の自己検査（「古い shadow を残すと bisimulation が気づく」）が消えた
- 根拠: `a_kept_shadow_is_not_a_fresh_open` と `bisimulation_holds_with_the_kept_shadow_mutant_too` は `bisimulate` の
  強さを `NoReopen` で確かめていた。代わりに挙げられた `mutant_rebase_keeps_the_old_package_is_killed` は `check_shadow`
  経由で、`bisimulate` を通らない。`ledger_j3.rs` の BISIM 行も消えた。ADR-0029 §6 R2 は `DeclineKeepsShadow` を
  「`Err` テストと oracle 13 が殺す」としているが、実際に殺しているのは `source()` の Ok/Err 判定だけ。
- 修正案: `bisimulate(&mut live, &[], None)` を `SaveMutant::RebaseKeepsOldPackage`（か `DeclineKeepsShadow`）で回して
  `is_err` を見るテストを戻し、ledger_j3 に行を足す。

### m3（Minor）: 意味が変わった 2 テストが、もう何も守っていない
- `numbered_names_refresh_after_rebase_after_save`: 書き換え後は rebase の前後で rels の中身が同じなので、
  `name_targets.take()` を消す変異（M2）を殺せない。R2 で上限超えの書き込みが decline されるようになり、
  この変異は書いた part ではほぼ等価になった。`rebase.rs` の「now reads through the ZIP entry's inflation limit」という
  コメントと合わせて、テストの doc に「R2 以降この無効化は（上限内では）結果を変えない」と書くか、変異を殺せる形
  （rebase 前に cache を作り、書いた rels の target を変える）にする。
- `a_sheet_grown_past_the_part_size_limit_is_not_rebased`: `scan_parts` の上限検査は到達不能になり、hook ごとテストが
  消えた。PR と ADR の note に書かれているので挙動の問題ではない。残すなら到達不能である旨のコメントで十分。

### n1（nit）: ADR-0024 と ADR-0029 の R2 note に「R2's)..」の二重ピリオド。

### n2（nit）: `after_save_shadow_is_a_fresh_open(m)` は `None` でしか呼ばれなくなった（引数が不要）。
`journal/commit.rs` の末尾に改行が無い。テスト用の `SERIALIZED` はスレッドごとに最後の出力を持ち続ける
（measure の 100,000 行の出力も残る。`take` しないテストではメモリが返らない）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）
