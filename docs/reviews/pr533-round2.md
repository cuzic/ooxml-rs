# PR #533 レビュー（Opus, round 2）

対象: impl/core-c6b-rebase-tests @ f5728d37f03c92a06d2601cfc6a136dad13dd934（stacked on #532 @ 88dd6cde。round 1 の head 1e7c10a2 からの差分）

## 結論（先に）
round 1 の m1（ADR note）と n1（compression の比較が効いていない）は解消した。#532 の round 1 修正に対応する
package テストと変異（`SpellingKeptOnKeep`、`SpellingFlagKept`、`SizeLimitIgnored`、`CompressionKept`）は
`package_mutants_are_killed` で死ぬ。`StrictPackage` の decline のテスト不足は #532 round 2 m1 で扱う
（テストは本 PR の package テストに入る）。converged: yes。

## 前ラウンドの解消状況
- m1: 解消。note (c) は「clean な木でもフラグを落とす（round 1 M1）」と、decline の範囲（registry が読めない、
  `max_package_bytes`、Strict、zip の不一致）と「`Err` は `to_bytes` の `Err` だけ」を書いている。
- n1: 解消。`a_rebased_part_has_the_compression_of_the_output` は writer が使わない方式（`Unsupported(99)`）を置き、
  `CompressionKept` 変異で落ちる。

## Findings

### n1（nit）: note (d) の「each with a mutant」の列挙に Strict の decline が無い
- 根拠: #532 round 2 m1。note (c) は Strict を decline に数えるが、(d) のテストと変異の列挙に対応するものが無い。
- 修正案: #532 m1 のテストを足すときに (d) にも並べる。

## 検証したこと（指摘なし）
- `71ab9b0b`（#532 の取り込み）の `git show --remerge-diff` は空（手での衝突解消なし）。
- 新しいテスト（`an_unreadable_registry_part_declines_and_changes_nothing`、
  `an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it`、
  `a_spelling_preference_on_a_clean_kept_part_does_not_survive_a_rebase`、
  `a_rebased_part_has_the_compression_of_the_output`）はいずれも decline 後の `to_bytes()` 不変・reopen 側の拒否・
  次の編集の一致を確かめている。
- `cargo test --workspace --all-features`（tip）: 2,849 passed, 0 failed（64 ignored）。
- CI: Rust ジョブ（test, clippy, codegen --check）はレビュー時点で pending。ほかの 8 ジョブは pass。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
