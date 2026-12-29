# PR #801 レビュー（Opus, round 2）

対象: loop-dg11 @ 6dec8afed3c657480534912062da283eb410c77d

## 結論（先に）
M1 は挙動で解消を確認した。`self.even_and_odd = on;` を外すと `settings_displayed` が落ち、戻すと
`cargo test -p ooxml-docx --all-features` は全件通る。`evenAndOddHeaders` を書く経路は `set_even_and_odd_headers` だけで、
保存値と食い違う経路は見つからなかった。converged: yes。

## 前ラウンドの解消状況
- M1: 解消（6dec8afe）。`refresh_section_uses` は `self.even_and_odd` を読み、`append_header_footer_story` と同じ値を使う。
  変異（代入を削除）で `settings_displayed` が失敗することを確認。
- m1: 未対応（owner 判断のまま。follow-up でよい）。
- m2: 未確認（PR 本文の変異結果。Minor のまま）。

## Findings
（Blocker/Major なし）

確認したこと:
- `evenAndOddHeaders` を書くのは `write_setting::<EvenAndOddHeaders>` の 1 か所だけ（`styles.rs` の `updateFields`、`notes.rs` の
  settings 書き込みは別要素）。
- open 時の値（`on_off`、不正値は on、複数 settings/重複要素は OR）と setter の整合: setter は settings part が 0 / 2 以上、
  要素の重複を拒否するので、OR と「先頭要素」の食い違いは起きない。不正な `w:val` は open 時 on、getter は `None`、
  `set(true)` は書き直して保存値も true で一致。同値で `unchanged` が早期 `Ok` を返す場合も保存値は `on` で、ファイルと一致。
- main の dg4b/dg5/dg7a: main は HEAD の祖先。main との差分は `settings.rs`、`refresh_section_uses` の追加、`styles.rs` の
  `write_setting` への切り出し、allowlist 2 行（`defaultTabStop`、`evenAndOddHeaders`。重複なし）だけで、dg5 の
  `even_and_odd` フィールドを共有する形に収まっている。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
