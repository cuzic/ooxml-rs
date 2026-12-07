# PR #532 レビュー（Opus, round 2）

対象: impl/core-c6b-rebase @ 88dd6cde0250e613995c9efb6d421c5274aaa8ed（積み上げ #533 @ f5728d37 と合わせて検証。round 1 の head cfad2f3d からの差分）

## 結論（先に）
round 1 の M1・m1・m2 はすべて挙動で解消した。clean な木（Layer 2 の記録 0 件と package の `Keep`）でも
attribute-spelling の保存フラグが落ち、round 1 のプローブは reopen と同じ出力になる。decline は `to_bytes()` と同じ
bytes を返し、package を変えず、そのあとの保存・rebase も普通に通る。新しく足された decline のうち
`StrictPackage` だけはテストが無く、変異が生き残る（m1）。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。round 1 のプローブ（`<a><b  x = '1'/><c/></a>`、clean な `b` にフラグ、rebase、`y="2"` を足す）を再実行し、
  rebased も reopen も `<a><b x="1" y="2"/><c/></a>`。package では clean な `xl/workbook.xml` にフラグを立て、
  一度 `PackageTooLarge` で decline させてから（フラグは残る。decline は何も変えない）縮めて rebase し、次の編集の
  `to_bytes` が reopen と一致した。`SpellingKeptOnKeep` と `SpellingFlagKept` は #533 のテストで死ぬ。
- m1: 解消。登録 part が読めないときは `Err` ではなく `RegistryUnreadable` の decline になる。doc の `# Errors` も直った。
- m2: 解消。出力の宣言サイズを `max_package_bytes` と比べ、超えたら `PackageTooLarge` の decline になる（`SizeLimitIgnored` は死ぬ）。

## Findings

### m1（Minor）: `StrictPackage` の decline にテストが無く、検査を消す変異が生き残る
- 根拠: `rebase_of` の `if package_rels.iter().any(|r| r.rel_type.starts_with(STRICT_NS_PREFIX))` を
  `if false && …` にしても `cargo test -p ooxml-core --all-features --lib rebase` は 22 passed（手で確認）。この変異では
  reopen が `StrictNotSupported` で拒む出力を rebase が受け入れ、「reopen と同じ」が崩れる。検査そのものは正しい：
  プローブ（`_rels/.rels` の officeDocument の型を `http://purl.oclc.org/ooxml/…` にして `set_part`）で
  `StrictPackage` の decline、`part == "_rels/.rels"`、bytes == `to_bytes()`、generation と `to_bytes()` は不変、
  rels を戻せば次の rebase は `same_package` で reopen と一致。AGENTS.md の「新しい拒否には必ずテスト」に足りない。
- 修正案: 上のプローブを #533 の package テストに入れ、変異（例: `StrictAccepted`）を `package_mutants_are_killed` に足す。

### n1（nit）: `OutputUnreadable` は到達できる入力が無く、テストも無い
- 根拠: 自分の writer の出力を読むので、entry 数の不一致や zip の読み失敗は起こらない前提の防御。
- 修正案: doc に「起きない想定の防御」と書くか、このままでよい。

## 検証したこと（指摘なし）
- 他の木ごとの状態（作者が挙げていないもの）:
  - 公開の変更 API（`LensMut`、`XmlDocument::{replace,remove,insert}_element_at`、`force_rerender`、`release_children`）のうち、
    dirty にせずに状態を残すのは `preserve_attribute_spelling` だけ（`set_attr` の同値、空の `remove_range`、
    `sort_attrs_by_key` の無変更、既存 prefix の `ensure_namespace_prefix` は何も変えない）。`release_children` は
    deferred の木だけで、clean な `Keep` の木の自分のソースに戻るだけ。
  - `SamePartDetached`（`DocToken` で判定）: walked の木は token が新しくなり、rebase 前のコピーは `WrongDocument`。
    `Keep` の木は token が残るので rebase 前のコピーを受け入れるが、その木のソースは変わらないので span はそのまま正しい
    （reopen 側にはそもそも同じ木のコピーが存在しない）。出力が壊れる経路ではない。
  - C2 のスナップショット（`replace_element_at` に渡す、span 付きの `RawNode` コピー）: walked の木で rebase 前に取ったものは
    旧ソースの span を持つ。ADR-0024 (e) が「保存後にスナップショットを空にする」と決めているので、責任は C6c（xlsx 側）。
  - package: `parse_options`・`id` は reopen と同じ扱い（id は package 単位で残る、plan の検査にだけ使う）。
- decline の区別: `to_bytes_rebasable` は `(bytes, Result<Rebase, RebaseDeclined>)` を返し、`RebaseDeclined { part, reason }`
  で成功と区別できる。`&self` なので decline は何も変えない（unreadable registry / Strict / over size でプローブ確認。
  どれのあとでも直してから rebase が通る）。
- main 取り込み: 該当なし（#532 は round 1 以降 main をマージしていない。#533 の 71ab9b0b は #532 のマージで、
  `git show --remerge-diff` は空）。main の最新は #533 に含まれる。
- バイト同一性: production の差分は `rebase.rs`（node と package）と `mutant.rs` だけで、`serialize`/`write_node`/
  `to_bytes`/`write_to` は不変。`rebasable_bytes_equal_to_bytes_on_every_fixture_with_and_without_edits` と
  `package_rebase_equals_reopen_on_fixtures`（全 fixture）は緑。
- `cargo test --workspace --all-features`（#533 の tip f5728d37）: 2,849 passed, 0 failed（64 ignored）。
- CI: Rust ジョブ（test, clippy, codegen --check、python-pptx oracle を含む）はレビュー時点で pending。ほかの 8 ジョブは pass。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
