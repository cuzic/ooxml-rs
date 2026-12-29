# PR #798 レビュー（Opus, round 2）

対象: loop-dg4b @ daa7fe425203031e061b66f0259e58b77c375bcf

## 結論（先に）
daa7fe42 で足した 2 つのテストが、round 1 の M1・m1 の変異をそれぞれ落とすことを、変異を実際に入れて確かめた。
変更はテストの追加だけで、プロダクトコードは round 1 から変わっていない。converged: yes（Blocker 0 / Major 0）。
m2（PR 本文に変異の記録が無い）と n1 は残っているが、follow-up でよい。

## 前ラウンドの解消状況
- M1: 解消。`format.rs` の `kind != Kind::Cols ||` を `true ||` にすると `section_format_equal_columns_attribute_changes` が落ちる（structure.rs:1148）。
- m1: 解消。`matches_attr` から `(Kind::PgNumType, "start") |` を消すと `section_format_same_start_with_whitespace_is_noop` が落ちる（structure.rs:1160）。
- m2: 未解消。PR 本文にまだ変異の記録が無い（挙動には影響しない）。
- n1: 未対応（nit）。

## 確かめたこと
- `cargo test -p ooxml-docx --all-features --test structure`: 56 passed（変異なし）。変異ごとに 55 passed / 1 failed で、落ちたのは上に書いたテストだけ。
- 新しいテストは等幅の `w:cols` で num・sep・space を 1 つずつ変え、`<w:cols` が 1 個だけ残ることも確かめている。プローブと変異はコミットしていない。

## Findings
新しい指摘なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1。m2 と n1 は round 1 からの持ち越し）
