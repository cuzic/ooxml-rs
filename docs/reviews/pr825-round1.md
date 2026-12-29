# PR #825 レビュー（Opus, round 1）

対象: test/xlsx-817-copy-writes @ 13b8ad7ce6395e41a9ee09ca95f2b75afef62fb9

## 結論（先に）
腕 `copy_writes_s` の差し込みは、ほかの腕を押し出さない（`vec` の長さ 1..=10 はそのままで、ブロックは足されるだけ）。腕ごとの件数も main 相当と揺れの範囲で並ぶ。
ただし、腕が「コピー先に書く」ことを守るはずの焦点のテスト `the_copy_writes_land_on_the_copy` と floor は、コピーの位置が変わってコピー先に書かなくなる変異でも通る（M1）。
content_seq スキップの変異が 0/5 である理由の説明は、手元のプローブと合わない（m2）。converged: no。

## 確かめたこと
- **腕ごとの件数**（`the_oracles_generators_draw_every_arm` の数え方、決定的シード 480 ケース）。main 相当はブロックの確率を 1e-12 にした手元の変異（乱数の流れは main と同じではない）。

  | 腕 | main 相当 | PR |
  | --- | --- | --- |
  | structural | 448 | 486 |
  | copy | 171 | 334（ブロックの約 160 を含む） |
  | name | 145 | 137 |
  | tab colour | 154 | 132 |
  | table rename | 119 | 104 |
  | column rename | 98 | 92 |
  | B2's thread | 60 | 74 |
  | copy writes | 0 | 168 |

  増減は ±15% 程度で向きもそろわず、揺れの範囲。どの腕も floor から十分離れている。構造上も、ブロックは `vec` を引いた後に `splice` で足すので、ほかの腕の 1 ケースあたりの件数は変わらない。
  減った腕に頼る変異の再確認は要らないと判断した。変わるのは fault の位置（`at % case.ops.len()` の分母が増え、ブロックの Content 操作が fault を受けることがある）だけ。
- **焦点のテストの検出力**（`MUT` 環境変数で切り替える手元の変異。コミットしない）:
  - コピー先の位置を 0 にする（ブロックの `SheetG` の `name: 2` → `0`。`Sheet3` はコピー元の `Sheet2` を指す）: `the_copy_writes_land_on_the_copy` も floor も通る。
  - `Resolver::place` の `Where::Sheet3` を sheet 1 に解決する: 同じく両方通る。
- **content_seq スキップの変異**（`formula_changed_among` のスキップを無効にする）: `journal::tests::oracle1` 全体（77 件、既定シード）が通る。
  `full_calc_after_a_copy` の手書きテストも全部通る。PR が必要だとする「コピー先へのスタイルだけの書き込みの後に列や行が消える」形を手で組んだ
  （`copy()`（位置 1 へ Cp）→ `Cp!A1` にスタイル → Cp の列 A 削除 / 行 1 削除）。PR のコードでも変異でも `(false, false)` で、oracle も落ちない。
  さらに、ブロックをスタイルだけの書き込み → 位置 1 へのコピーに替えた変異（後ろの構造操作が Cp に届く）で `oracle1_with_structural_ops` をシード 1・2 で回したが、どちらも通った。
- **乱数の流れ**: この head の CI は、Rust の test/clippy/codegen ジョブがまだ終わっていない（それ以外は緑）。`compaction`・`bisim`・`ledger_j2`・`fast` の floor はそのジョブの結果で判断する。
- **他の open PR**: `journal/tests/oracle1.rs` に触る open PR は #825 のほかにない。

## Findings

### M1（Major）: 焦点のテストと floor が、コピー先に書かなくなる変化を見つけない
- 根拠: `the_copy_writes_land_on_the_copy` の doc は「コピーの名前や位置が変わって腕が拒否だけになるのを防ぐ」とするが、確かめているのは「コピーが記録された」「拒否が 0」だけ。
  ブロックのコピー先を位置 0 にする変異でも、`Where::Sheet3` を sheet 1 に解決する変異でも、書き込みはすべてコピー元 `Sheet2` に受理されて通る。
  floor（`"copy writes"`）は生成された `GenOp` を数えるので、これも変わらない。このとき腕はコピー元への書き込みだけになり、#783 の 2 つの変異の検出（4/5・5/5）が黙って消える。
- 修正案: 焦点のテストで、各ブロックの後に `p.j.shadow().sheet_names().nth(2) == Some("Cp")` と、ログに `Op::Cell { sheet, .. }` で `sheet == p.j.sheet_id(2)` のものが
  コピー後の書き込みの数だけあることを assert する（上の 2 つの変異で落ちることを確かめる）。

### m1（Minor, follow-up 可）: ブロックはコピー先への構造操作とコピーのコピーへの書き込みを引かない
- 根拠: `SGen` は sheet 0/1 しか指さず、`Where::Sheet3` の書き込みはブロックの中だけ。#783 round 3・4 の総当たりの後続操作のうち、
  Cp の名前変更・`delete_sheet`・Cp のコピー（Cq）は通常の sheet 操作の腕で後ろに引かれうるが、Cp の行・列の削除、Cq への書き込み、Cq の後で Cp に書く形は引かれない。
  コピー元は常に `Sheet2`、位置は常に 3 番目で、コピー元がセッションの足したシートや先のコピーである形も出ない。
- 修正案（follow-up）: ブロックの後ろに 0.5 の確率で `StructOp { sheet: 2, .. }`（行 / 列、挿入 / 削除、`at` 0..2）を 1 つ足せる `GenOp` を用意するか、`SGen` の sheet を 0..3 にする。
  コピー元の `which` と位置の `name` も 1/4 程度で揺らす（位置 1 なら既存の `Sheet2` 系の操作がコピーに届く）。

### m2（Minor）: content_seq スキップの変異が見つからない理由の説明が、プローブと合わない
- 根拠: 上の「確かめたこと」のとおり、PR が挙げる形（コピー先にスタイルだけ → その列・行の削除）を手で組んでも、変異は `(false, false)` のままで観測できない。
  #783 で継承マークの `base_formula` がコピー元の基準になったため、このスキップは今の経路では結果を変えない（等価変異）可能性がある。
  また oracle 1 の `cache/flag` 節は Journal 側の期待値に Journal 自身の `dead_fx_changed` を使う（`predicates.rs` の `set_changed`）ので、Journal が余計に立てる向きの誤りは、どの形でも oracle 1 では見えない。
- 修正案: PR 本文の説明を「手で組んだ形でも観測できず、等価変異の可能性がある」に直す。スキップが本当に要るか（観測できる入力があるか）は #817 の follow-up として別 Issue で確かめ、
  要らないならコメントを直す。受け入れ条件（3 つのうち 2 つ）は満たしているので、この PR を止めない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
