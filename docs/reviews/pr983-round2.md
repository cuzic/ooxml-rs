# PR #983 レビュー（Opus, round 2）

対象: fix/docxjs-ragged-rows @ 3f1f2e5452feeb78ecc2a70c5e068c84005c9b27

## 結論（先に）
round 1 の Major 3 件はどれも挙動で直っている。ooxml-docx と ooxml-docx-wasm のテストは 0 failed、CI の Rust ジョブも緑。
短い行の表に対する ooxml-docx の編集は、§7 の 5 操作がクリーンに拒否し、`set_cell_text` と `cell_at` は存在するセルだけを扱うので、
`Ok` で壊れた出力を書く経路は見つからなかった。converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）。

## 前ラウンドの解消状況
- M1: 解消。`create_table_refusals_are_atomic` は 2 列の grid に 3 セルの行、`decorated_table_atomic_refusals` は 1 セル多い行で、
  どちらも実際の `InconsistentGrid` を確かめている。`cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features --no-fail-fast`
  は全バイナリ 0 failed。CI の `test, clippy, codegen --check (Rust 1.99)` は pass。
- M2: 解消。ADR-0011 の post-acceptance note は実装どおり（`validate` は `col > len` だけを拒否、§7 の 5 操作は `read_grid` で拒否、
  `cell_at`/`set_cell_text`/`table_grid_columns` は通る。Python binding に `insert_table` は無い）。
  `ragged_table_is_refused_by_later_grid_edits` は 5 操作とも `refused`（保存結果のバイト一致を assert する）を通っている。
  `read_grid` の条件を `!=` から `>` に変える変異でこのテストは落ちる。追加のプローブ（コミットしない）で、短い行の存在しない
  セルへの `set_cell_text` は `NoSuchCell` でバイト一致、存在するセルへの書き込みは `Ok` で再読込でき、`cell_at` は範囲外で `Err`。
  表を編集するほかの公開 API（TrackedChanges の `insert_rows`/`delete_rows`）も `locate_table` を通るので同じく拒否。
  wasm と Python binding に §7 の操作を呼ぶ経路は無い。
- M3: 解消。`grid()` と `countBreaks` は `reduce` になり、13 万行のテストがある。`grid()` を spread に戻す変異でテストは `RangeError` で落ちる。
  この PR が触った範囲に、ほかの row 数に比例する spread は無い（`push(...rec.inlines)` 3 か所は既存コードで、この PR の差分の外）。
- m1: 解消。段落で終わるヘッダーに余分な空段落がある場合を差として残すテストが入り、`|| v.at(-2)?.t !== 'tbl'` を消す変異で落ちる。
  適用範囲は `sections[n]` の配列の値だけで、round 1 の見立てと変わらない。
- m2: 記録のみ（変更なし、ADR-0038 の note に 2 つの拒否が書かれた）。
- m3: 解消。main の取り込みで ADR-0038 の末尾は main の du13 節を先に、この PR の note を後に置き、両方残っている
  （`git show --remerge-diff 49264fe3` で確認）。note と PR 本文は「#978 merged」、score は M1 43 of 43 / all 46 of 182 で scoreboard.md と一致し、
  CI の docx-JS harness and scoreboard ジョブ（`--check` を含む）は pass。「M1 complete」とは書いていない。現 main とも衝突なし。
- m4: 未対応のまま（owner の Office 確認 ~01-10 の項目。この PR の収束を止めない）。

## Findings
なし。

## 検証
- 手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features --no-fail-fast -- --test-threads=2`（0 failed）、
  `packages/docx/build.sh` の後 `node --test packages/docx/test/*.test.mjs packages/docx/test/docxjs/*.test.mjs`（160 pass / 0 fail）、
  変異 3 件（`read_grid`、`grid()` の spread、`withoutExtraStoryParagraphs` の表条件）はそれぞれテストで落ちる。
- CI: Rust、DOCX package tests、docx-JS harness and scoreboard、Python（ubuntu / windows）、python-docx read-back は pass。
  `libreoffice` ワークフローはこのレビュー時点で pending。
- 同じファイルに触る open PR は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
