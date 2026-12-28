# PR #733 レビュー（Opus, round 1）

対象: fix/xlsx-sst-count-scope @ 3e9a3f7646839ac68a9f03de77ab6cee7ecf876d

## 結論（先に）
`scan_sheet` と `shared_in_tree` を `sheetData/row/c` に揃える方針は正しく、compaction・`unshare`・R4 の数え直しとも一致する。
ただし同じ「`scan_sheet` が読む数」を差分で保つ `edited_shared`（`SharedDelta`、ADR-0032 M4）が全深さの `c` を数えたままで、
範囲外の `t="s"` を消す編集のあと、メモ経由の refs が 1 少なくなる。この PR が新たに作るずれで、プローブで再現した。
converged: no（Major 1）。

## Findings

### M1（Major）: `edited_shared` が範囲外の `t="s"` を差し引くため、メモ経由の refs が数え直しとずれる
- 根拠: `registry/strings.rs` の `SharedDelta`（`is_shared_cell`、`old_tag`、`removed_text` → `count_t`）は、
  再描画されたノードと消えたテキストの中の SML `c` を、深さを見ずに数える。この PR で `scan_sheet` の `shared` は行のセルだけになったが、
  `shared_now` は「行だけの source の数 + 全深さの差分」を返す。
  プローブ（コミットしていない）: `Workbook::new` で `Sheet1` の A1/A2 に共有文字列を書き、
  `<dataValidation type="whole" sqref="C1"><formula1>1</formula1><c t="s"><v>0</v></c></dataValidation>` を足す
  （`scan_sheet` = (2, 1)）。Journal で `remove_validation("C1")`、続けて `Sheet2!B1` に文字列を書く。
  `SharedStrings::activate_with` の `VERIFY_SST_SCAN` が panic する: メモ経由は refs 1、全シート走査は 2。
  PR 前は両方が全深さで数えていた（3 − 1 = 2 と 2）ので一致していた。つまりこの PR が持ち込む退行。
  影響: debug/テストでは panic（`compact_sst_inner` の `debug_assert_eq!(counted, reg.refs)` も同様に落ちる）。
  release では、逐次 `Workbook` の保存で `sst/@count` が 1 少なくなり、`Ok` のまま誤る（Journal の保存は数え直しを書くので、出力は正しい）。
  入力は珍しい（範囲外の `c`）が、この PR が対象にしているのとまさに同じ種類の入力。
- 修正案: `SharedDelta` が数えるのを `sheetData/row/c` だけにする。
  `walk` に「親が root/`sheetData`/`row` の道の上か」を渡して、`added` と `old_tag` はその深さの `c` だけを数える。
  `removed_text` は、その道の外（`row` の内容でないテキスト）ならそもそも数えない。`row` の内容の中にある `c` は、
  入れ子の要素を数えないように深さ 0 のものだけを数える（`sheetData` の内容が消えたときは、`row` の下の深さ 1 のものを数える）。
  それが難しい場合は、道の外で `<c` を含むテキストが消えたら `opaque` にする（全体を読み直す）のが最小。
  上のプローブ（範囲外の `c` を持つ `dataValidation` を消す）と、`extLst` の中の `c` を消すケースを回帰テストにする。
  変異: `walk` の道の判定を外したら、このテストで落ちること。

### m1（Minor）: ADR-0006 §5 の `count` の定義が「every sheet part の `t="s"` cells」のまま
- 根拠: `docs/adr/0006-xlsx-phase2-shared-strings-and-styles.md` §5 は、セルの位置を書いていない。
  この PR で、逐次 `Workbook` の保存・`copy_sheet`・`share()` の `sst/@count` が、範囲外の `t="s"` を持つシートで変わる（PR 本文に記録あり）。
- 修正案: ADR-0006 §5 に post-acceptance note として「`sheetData/row/c` のセルだけ（#721）」を 1 行足す。
  ADR-0032 の M4 行（`edited_shared` の差分）にも同じ定義を書く（M1 の修正と同時に）。

### m2（Minor、#720 との干渉。Open question 1 への回答）
- #720（`perf/xlsx-u2-style-tree`）の `registry/styles.rs::scan_tree` は、`t="s"` を全深さで数えて
  `VERIFY_TREE_COUNT` で `scan_sheet` と比べる。両方が入ると、この PR のテストのシートで panic する。
  そのうえ `scan_tree` の `shared` は TextMemo に入り、`shared_now` 経由で refs になる。そのため release でも M1 と同じずれになる。
- #720 が先にマージされる前提で、#733 に main を取り込んだあとに直すこと:
  - `scan_tree` の 1 回の walk のままにする。スタックに `(node, level)` を積む（root=0、root 直下の SML `sheetData`=1、その直下の SML `row`=2）。
    `out.shared` は、親の level が 2 の SML `c` だけを数える（`t` を trim して `"s"`）。範囲外の `c` は `out.shared_elsewhere` に数える。
    `max_s` は今までどおり全深さ。
    `super::shared_in_tree(doc)?` を呼ぶと、セルの 2 回目の walk になる（U2 は性能の PR）。さらに `Result` も返すので、
    1 回の walk の中で数えるのがよい。
  - `TreeCountRowsOnly` 変異と `TREE_COUNT_OFF` を `scan_tree` にも効かせるかは、`shared_in_tree` に合わせる
    （少なくとも、`VERIFY_TREE_COUNT` の比較が `(shared, max_s)` のままで通ること）。
  - `scan_tree` の doc コメント「of every element at any depth」を、`max_s` だけの話に直す。
  - `shared_cells_outside_rows_are_not_counted` を、#720 の経路（style の活性化がツリーを走査する）でも通す。

## 確認して問題なしとしたもの
- **compaction が範囲外セルの `si` を消すか**: 消さない。`compact_sst_inner` が落とし・付け替えるのはセッション項目（`>= base.entries`）だけで、
  Base の項目は番号を保つ。範囲外セルは Base にしかない（範囲外に書く API は無く、`copy_sheet` はインデックスをそのまま写す）。
  リセットの条件 `counted == base.refs` は、この PR で両辺とも行だけになった。範囲外セルがあるシートも、Base ノードに戻れるようになった（前は不一致で再描画していた）。
  逐次の `share()`/`unshare` は `si` を消さない。データ損失は無い。
- **拒否の増減**: `unshare` の旧条件「全深さの数 ≠ 行の完全一致 `"s"` の数」と、新条件「`shared_elsewhere > 0` または 行の trim の数 ≠ 行の完全一致の数」は、
  全深さ = 行(trim) + 範囲外 で、行(完全一致) ≤ 行(trim) なので同値。拒否はどちらでも、`fork` に書く前に返る（Err ⇒ byte-identical は不変）。
- `scan_sheet` の道の追跡（`depth`/`on_path`、`Empty` は深さを増やさない、非 SML の要素も深さに数える）は、`shared_in_tree` の root→`sheetData`→`row`→`c` と一致する。
- `max_s` は全深さのまま。styles 側の挙動は変わらない。
- `edit.rs`、`sheet_ops/grid.rs` の削除セルの `t="s"` 計数は、もともと行のセルだけ。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
