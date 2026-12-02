# PR #261 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j2a @ 3e9258429a059d0bb51c7acbd131c89e4b26201c

## 結論（先に）
converged: yes。round 1 の M1（構造操作で carried style seed が落ちる）と m1（テスト用 changed set に carried が無い）は
挙動で直っている。origin/main のマージ（`commit.rs` と ADR note の手解き）は両側を残しており、J1g の net style seed、
`nothing_written` ガード、`skipped`/`R3SubtractChanged` の mutant 経路も生きている。新しい指摘は nit 1 件のみ。

## 前ラウンドの解消状況
- M1: 解消。`Carry` が `style_seq`（呼び出し時に sensitive だった最後の style 書き込み）と `base_s` を持ち、
  `close_epoch` が epoch をまたいで引き継ぐ。`calc_inputs` は carried セルについて現在の `s` が Base の `s` と違う間だけ
  style seed を出す（net）。`m1_a_sensitive_style_write_before_a_structural_op_stays_a_seed` で save 後の `E1` が空になる。
  変異 `DropCarriedStyleSeeds` はテストと下の生成プローブの両方で落ちる。
- m1: 解消。`changed_cells()` と `journal_record().changed` に carried のキーが入る
  （`m1_changed_cells_include_carried_marks`）。

## マージ（3e925842）の確認
`git show --remerge-diff` で見た。`commit.rs` の 3 か所の衝突はどれも両側の和: `dead_fx_changed` の OR と
`R3SubtractChanged` の `mutated`、`changed_by_sheet` の carried ループと `SkipGrowsDimension` ループ、save 時の
`carried.clear()`/`mark_maps` 更新と `skipped.clear()`。`nothing_written` の条件（seed・style seed・formula-set 変化が
どれも無ければ `finish_calc` しない）は main と同じ。非 carried セルの style seed（`differs && style_seq`、R2 の復元で
`style_seqs` が空になる J1g の扱い）も変わっていない。ADR note は J2a と J1g acceptance の両段落を残している。
`cargo test -p ooxml-xlsx --all-features --lib journal`: 312 passed / 11 ignored。

## 確かめて問題がなかったこと（手元のプローブ。コミットしていない）
- 判定は呼び出し時の sensitivity による（save 時ではない）: sensitive でないときに `A2` を太字 → `E1` に CELL 式を書いて sensitive にする
  → insert しても seed は無い（insert しない場合と同じ）。逆に sensitive なときに書いてから `E1` を数値にして
  sensitive でなくしても、insert の前後で seed は同じ 1 件。
- dead id: `A2` を太字 → insert(50) → `delete_rows(1,1)` で seed が消え、`insert_rows(1,1)` で同じ位置にできた新しい行にも
  seed は戻らない。同じ epoch で書いた列を削除してから挿入し直す場合も同じ。save したファイルも開ける。
- 構造操作が続く場合（epoch 1→2→3→4）: seed は移動先の `B4` についていく。epoch 3 の内容書き込みと次の op のあとも残る。
  epoch 4 で Base の style に戻すと、次の op のあとも seed は無い（net）。`rebuild` は `same()`（carried を含む）と
  seed が twin と一致し、save のバイトも twin と同じ。
- 生成ケース 300 件（sensitive ブック。style（bold/italic/`Format::new()`）・数値・`E1` の sensitive 化と解除・
  両軸の insert/delete を混ぜた 2〜15 手、`Pair::step` で逐次と比べる）: 毎手 P が一致、拒否で状態が変わらない。
  最後に (a) sensitive な呼び出しで `s` を変えた、生きている Base id のセルのうち `s` が Base と違うもの（383 件）が
  すべて style seed に入る、(b) seed はどれも sensitive な style 呼び出しを受けたキーにだけ付く（dead や新しい id には付かない）、
  (c) `rebuild` 後の `same()`・seed・save バイトが feed し直した twin と一致する（carried mark は合計 754）。
  `DropCarriedStyleSeeds` を入れると (a) で最初の数ケースのうちに落ちる。

## Findings
### n1（nit）: ADR の J2a note が `Carry` の古い形を書いている
- 根拠: `docs/adr/0024-xlsx-edit-journal.md` の J2a 段落は `Carry { content_seq, base_formula }` と書き、carried
  style seed（net で、呼び出し時の sensitivity による）に触れていない。PR 本文の「Round 1 fixes」には書いてある。
- 修正案: note の `Carry` の欄に `style_seq`, `base_s` と net の規則を 1 文足す。

（参考。指摘ではない）carried セルの style seed は「現在の `s` が Base の `s` と違う」で net を判定する。非 carried の J1 経路は、
内容が違うまま style だけ Base に戻ったセルでも seed を残す（余分な strip で、許される向き）。J2b で oracle 1 に構造操作が入ったら、
この 2 経路の差が oracle の net 判定とずれないかを見ておくとよい。

CI の `test, clippy, codegen --check` はレビュー時点で pending だった。マージ前に緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
