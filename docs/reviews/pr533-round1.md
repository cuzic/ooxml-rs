# PR #533 レビュー（Opus, round 1）

対象: impl/core-c6b-rebase-tests @ 1e7c10a2b84f5a07f5187a62bc18bbde9819e5bb（stacked on #532 @ cfad2f3d）

## 結論（先に）
package oracle は全 fixture（3 形式）で `set_part`・`stage_part`（決定 2）・`add_part`・`remove_part` を混ぜた
ラウンドを reopen と比べ、`Err ⇒ 無変更`、decline、stale plan もテストされている。production の差分はテスト専用の 3 行だけ。
本 PR のコードに Blocker/Major は無い。ADR note は #532 M1 の修正に合わせて直す必要がある（m1）。
converged: yes（#532 の M1 修正に伴う note の更新は #532 の再レビューで確認する）。

## 前ラウンドの解消状況
（round 1）

## Findings

### m1（Minor）: ADR note (c) の「every dirty flag, count and attribute-spelling preference を落とす」は clean な木で成り立たない
- 根拠: #532 round 1 M1（clean な木・package の Keep 経路ではフラグが残る）。note (e) の「既知の reopen との違い」にも無い。
- 修正案: #532 M1 の修正に合わせて (c) を直すか、残すなら (e) に書く。Open question 1 の結論（#532 m1: decline を推奨）も note に記録する。

### n1（nit）: oracle の `compression` 比較は効いていない
- 根拠: `rebase_after_save` の `part.compression = compression;` を消しても `package_rebase_equals_reopen_on_fixtures` は通る
  （手で確認）。書き直しで方式が変わるのは Stored/Deflated 以外の元方式だけで、fixture にも操作にも無い。影響はほぼ無い。
- 修正案: Stored/Deflated 以外の方式の entry を `set_part` で置き換える手作りの zip を 1 件足すか、変異表に「同値」と書く。

## 検証したこと（指摘なし）
- `cargo test -p ooxml-core --all-features rebase`: 18 passed（`package_mutants_are_killed`、`layer2_mutants_are_killed` を含む）。
- `cargo test --workspace --all-features`（tip）: 2,845 passed, 0 failed。CI の Rust ジョブ（python-pptx oracle を含む）はレビュー時点で pending。
- 手書き変異（production を直接書き換え）: `to_bytes_rebasable` の Keep 条件から `!part.detached` を外す →
  `detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original` で死亡。
  （ほかに #532 側の 2 件と、上の n1 の 1 件が生存。）
- `a_stale_rebase_is_refused_and_changes_nothing`: 編集後・使用済み・他 package の rebase がいずれも `Err` で、
  `to_bytes()` が直前と同一。`a_registry_plan_made_before_a_rebase_is_stale_after_it` で plan が stale になる。
- 計測表の数値は手元の release 再計測と一致（#532 のレビュー参照）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
