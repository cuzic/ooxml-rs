# PR #925 レビュー（Opus, round 1）

対象: fix/xlsx-907-inverted-range @ c4a9564043b7ca2a08b0c26fa3fc63b5ab7d0598

## 結論（先に）
逐次の `Worksheet::move_range` は直っている（検査は `structural_calc = None` とゼロオフセットの早期 return より前にあり、
テストは入力とバイト比較し、検査を消す変異で両テストとも落ちる）。ただし Journal 側は「shadow が同じ呼び出しで拒否するので
検査は要らない」という前提が成り立たない。`accept_move` は shadow の呼び出しの前に `cells_in_range(range)` を呼び、
2 行以上反転した範囲で間に行があると slice の範囲外で panic する。converged: no。

## 前ラウンドの解消状況
（round 1）

## Findings
### M1（Major）: Journal の `move_range` が 2 行以上反転した範囲で panic する（`InvalidArgument` にならない）
- 根拠: `crates/ooxml-xlsx/src/journal/move_range.rs:59-66` が shadow の `move_range`（:76）より前に
  `ws.cells_in_range(range)` と `cells_in_range(d)` を呼ぶ。`worksheet.rs:797` の `cells_in_range` は
  `first.row..last.row + 1` を `cells_in_index` に渡し、`rows[first..end]`（:813）で `first > end` になる。
  プローブ: B1:B8 に数値を入れたブックで `Journal::move_range(Sheet1, {first: B6, last: B2}, 0, 3, false)` →
  `slice index starts at 5 but ends at 2` で panic。同じ範囲の逐次呼び出しは `InvalidArgument` で入力とバイト同一（正しい）。
  PR のテストは反転を 1 行・1 列だけにしているので（`B3:B2` は `2..2` の空範囲）この経路に届かない。
  `shifted()` が `None` になる場合（オフセットで外へ出る）は `apply_seq` に直行するので問題ない。
- 修正案: `accept_move` の先頭（`shifted` の前）で `MoveSpec::check_range(range).map_err(JournalError::Op)?` を呼ぶ
  （`MoveSpec` は `pub(crate)` で届く）。テストに 2 行以上の反転（例 `B6:B2`、`E3:B3` で間にセルがある形）を両側で足し、
  Journal 側の検査を消す変異で落ちることを確かめる。

### m1（Minor, follow-up）: 同じ未正規化の `CellRange` を受ける他の公開 API
`read_range` と `clear_range`（`clear_targets`）は `read_range::normalized` で正規化している。次は正規化も拒否もしていない:
- `Journal::declared_rich_text`（`journal/public.rs:531`）: `cells_in_range(range)` を直接呼ぶので M1 と同じ panic を読むだけで再現できるはず（未実行）。
- `Workbook::filled_cells`（`range.rs:134`、`partition_point` で切り出す）、`Worksheet::remove_cell_hyperlinks`、
  `unmerge_intersecting` / `reset_merge_follower_styles`、`clear_static_array_row`、`set_array_formula`、
  `Journal::cell_styles` / `merge` / `unmerge` / `set_array_formula`: 反転時の挙動は未確認。
  `set_shared_formula(_master)` は範囲を検査して `InvalidArgument` を返している。
- 根本の候補は `cells_in_range` で反転範囲を空にする（または `normalized` を通す）こと。この PR の範囲外なので別 Issue にする。

### m2（Minor）: Journal テストは前置き op ありなので「入力とバイト同一」を直接は見ていない
- 根拠: `refused` は `prefix` が空のときだけ `a == base` を確かめる。新テストは `[num("A1", 5.0)]` を渡す。
  「見なかった Journal と同一」は確かめているので挙動の保証は足りるが、空の prefix の組を 1 つ足すと `Err ⇒ byte-identical` を直接見られる。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

公開挙動の変更（反転範囲は `InvalidArgument`）は PR 本文に書かれている。M1 を直したら本文の「Journal に別の検査は要らない」の記述も直すこと。
