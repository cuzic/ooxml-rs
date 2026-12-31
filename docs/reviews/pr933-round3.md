# PR #933 レビュー（Opus, round 3）

対象: fix/xlsx-923-drop-emptied-rows-2 @ a72f88c3449b9c4c0edd11063051e17498ee07da

## 結論（先に）
round 2 の M2 は直った。行を消す分岐が `add_removed(doc.source(), row)` を呼ぶようになり、keep.rs の新しいテストは、この行を外す変異で落ちる。
行を消す経路と行の削除の経路も比べ直した。消えた行の中身は、どのテーブルでも記録から漏れていない。Blocker と Major は 0。converged: yes。

## 前ラウンドの解消状況
- M2: 解消。新しいテスト `a_dropped_row_with_a_scan_name_in_an_attribute_drops_the_style_registry` を確認した。名前空間の宣言の値と `x14ac:dyDescent` の値の 2 件で、スタイル登録表を捨てることを確かめている。テストはこの head で通る。変異（追加された `add_removed` の行をコメントアウト）を入れると、このテストが落ちる（`journal::keep::` 33 件中 1 件失敗）。
- M1（round 1）: 解消済みのまま（`drop_emptied` の 5 件が通る）。
- m1: #934 で扱う。

## 二つの経路の比較（記録の漏れ）
行の削除（`row_number.is_none()`）と、空になった行を消す新しい分岐が、計画に入れるもの:

| 記録 | 行の削除 | 空になった行を消す |
| --- | --- | --- |
| `drop_rows.push(ri)` | あり | あり |
| `removed` の報告 `row N` | あり | あり（このほかに各セルの `cell X` も報告する） |
| `deleted_uses.add_removed(row)` | あり | あり（a72f88c3 で追加。セルの分は個別にも入る。最大値を取るので二重に入っても無害） |
| `deleted_uses.add_container(data)` | `drop_rows` が空でなければ | 同じ |
| `deleted_strings` / `deleted_string_cells` | セルの走査で数える | 同じ走査で数える |
| `formula_cells`（式の経路） | セルの走査 | 同じ |
| `RowMove.removed_rows` | `Axis::Row` のときだけ | 列の操作では作られない（全体を再構築する） |

`spans` の書き換え（`plan.spans`）は消える行にも入る。だが `renumber` は `remove` より先に走るので、添字はずれず、書き換えた後で行ごと消える。ほかに漏れは見つからなかった。

## 手元で回したもの
- `cargo test -p ooxml-xlsx-oracles --all-features --lib -- journal::keep::`（33 件通過）
- `cargo test -p ooxml-xlsx --all-features --lib -- drop_emptied`（5 件通過）
- M2 の変異（上記）。変異はコミットしていない。
- CI はレビュー時点で 5 件 pass、5 件 pending。マージ前に全緑を確かめること。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0。m1 は #934 で別に扱う）
