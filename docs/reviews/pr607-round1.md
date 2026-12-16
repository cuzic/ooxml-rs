# PR #607 レビュー（Opus, round 1）

対象: fix/xlsx-journal-name-edit-record @ 9708d93696c5dbad5295af99ec156f6886ef3885

## 結論（先に）
`commit_name_edit` が Phase1 の結果を `record_structural(inv, false, 0)` で記録し、`accept_barrier` が
それを seq ごとに `calcs` に入れる変更は、PR #600 m1（#602）を直している。Journal 経路の `set_autofilter` /
`remove_autofilter` の保存結果は、数式キャッシュ・`fullCalcOnLoad`・`sst/@count` が直接経路と一致した。
複数の barrier、後続のセル書き込み、行削除と混ぜても一致した。Blocker と Major は見つからなかった。
converged: yes。

## 前ラウンドの解消状況
初回ラウンド（#600 round 1 の m1 は、下の P1〜P4 のプローブで解消を確認した）。

## 確認したこと（プローブは手元のみ。コミットしていない）
`journal/tests/barrier.rs` に一時テストを足し、oracle 1 の `Pair`（`step` / `step_structural` / `finish`）で
両経路を走らせ、`Doc::caches`、`full_calc_on_load`、`sharedStrings.xml`・`sheet1.xml`・`workbook.xml` のバイト列を比べた。

- **P1 `t="s"` キャッシュの剥がし**（`sst_cells_removed = 0` の妥当性）: `E1 t="s"` が
  `IF(ROWS(_xlnm._FilterDatabase)>0,…)` のキャッシュを持ち、`F1 t="s"` が通常の文字列、base の `count="2"` が実数と一致する入力。
  `set_autofilter` のあと、両経路とも E1 の `t`/`<v>` を剥がし、`sst count="1"` を書いた（バイト一致）。
  後にセル書き込みを足しても一致した。PR の Open question 2（0 を渡す）は、この挙動で正しい。
  - 参考（この PR の問題ではない）: base の `sst/@count` が実際の参照数と食い違う入力（テスト補助の `package` は
    `count` を `si` の数で書く）では、sequential は実数を数え直し、Journal は base の値から差し引くため、`count` がずれる。
    表の見出しを足す `add_table` でも同じずれが出る（P5/P6）ので、Journal の既存の挙動で、名前編集に固有のものではない。
- **P2 複数の名前編集**: `autofilter → remove_autofilter → autofilter → 同じ範囲の autofilter（定義が変わらない）`。
  一致した。最後の op は `changed` が空なので何も記録せず、前の記録はそれぞれの seq に残る。
- **P3 名前編集のあとのセル書き込み**: 剥がされた E1 に値、F1 に数式を書く。一致した（剥がしと後続の書き込みは
  sheet op と同じ仕組みで解決される）。
- **P4 構造編集との組み合わせ**: `autofilter → delete_rows → 書き込み`、`delete_rows → autofilter → delete_rows（拒否）`、
  `delete_rows` だけ。いずれも calcChain・fullCalcOnLoad・キャッシュが一致した（`finish` の
  「the logged calcChain flag」の照合も通る）。
- **P5 拒否のあと**: `set_autofilter("A1:XFD1048577")` が `Err(InvalidReference)` のあとに `add_table`、`merge`。
  `Pair::step` の Err ⇒ 状態不変の照合が通り、後の barrier が古い記録を拾っていない
  （`commit_name_edit` は先頭で `structural_calc = None`。shadow に記録を残す経路は、ほかに無い）。
- **古い `structural_calc` を拾う barrier**: `record_structural` を呼ぶのは行列の op、sheet op、`copy_sheet`、
  名前編集だけ。Journal はそれぞれの経路（`structural.rs:64`、`sheets.rs:162`、no-op の `mod.rs:609`）で取り切っており、
  shadow は bytes から開く（`Journal::open`）ので、ほかの barrier（`add_table` など）が前の op の記録を拾う経路は見つからなかった。
- **replay / truncate**: replay は `calcs.clear()` のあと `accept` → `accept_barrier` を通るので記録が作り直され、
  truncate は `calcs.split_off` で落ちる。sheet op と同じ置き場所なので、追加の処理は要らない。
- テスト: `cargo test -p ooxml-xlsx --all-features --lib journal::tests::barrier` 56 passed。
  CI の Rust ジョブ（test, clippy, codegen --check）はレビュー時点で実行中。それ以外の完了したジョブは緑。
- 他の open PR: #605 が `journal/mod.rs` と `journal/tests/mod.rs` に触れるが、`git merge-tree` で衝突しない。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
