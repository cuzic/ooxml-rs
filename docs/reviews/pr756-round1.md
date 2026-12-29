# PR #756 レビュー（Opus, round 1）

対象: test/xlsx-729-copy-order @ b9ded99a65fc499c89c85986074c46712e2fd0c8

## 結論（先に）
テストのみの PR で、Issue #729 の 2 つの穴（pr728-round1 m1、pr720-round1 m2）はどちらも、指摘した変異については塞がっている。
live の順だけを逆にする変異は新しいテスト 1 件だけで落ち、`row/@s` を読まない walk は `VERIFY_TREE_COUNT` を切っても落ちる。
ただし `scan_tree` の別の壊し方のうち 2 つ（`c/@s` の `trim` を外す、`sheetData/row` の外にある `c/@s` を読まない）は、
比較を切ると lib のテストが全部通る（m1）。挙動は正しく、テストの穴なので Minor。converged: yes。

## 前ラウンドの解消状況
round 1 なので無し。元の指摘の解消状況は下の「検証」に書いた。

## 検証

手書きの変異はコミットせず、環境変数で切り替えて 1 回のビルドで回した。`VERIFY_TREE_COUNT` の既定値を環境変数で false にし
（比較の panic を切った状態）、`cargo test -p ooxml-xlsx --all-features --lib` を走らせた。
変異なしでは lib のテストが全部通る（1440 passed）。`scan_tree` の変異は、`style_value` を `scan_tree` の中だけで写したものに入れた
（`style_value` は `StyleDelta` も使うので、元の関数は変えていない）。

| 変異 | 結果（比較を切った状態） |
| --- | --- |
| live だけ `copies.into_iter().rev()` | `a_copy_of_two_tables_numbers_them_in_staging_order` の 1 件だけ落ちる。pr728 m1 は解消 |
| `row/@s` を読まない | `a_copied_row_style_refuses_appends` ほか journal のテスト 11 件が落ちる |
| `col/@style` を読まない | `journal::tests::style_scan` の 2 件が落ちる（`the_style_delta_reads_col_style` など） |
| SML 以外の名前空間の `c`/`row`/`col` も数える | `the_style_delta_without_a_source_maximum_is_added` の 1 件が落ちる |
| `c/@s` を読まない、値を 1 減らす | 46 件・56 件が落ちる |
| `c/@s` の `trim` を外す | **全部通る**（lib 全体） → m1 |
| `sheetData/row` の外（`mc:AlternateContent` の中など）にある `c/@s` を読まない | **全部通る**（lib 全体） → m1 |

- `#[cfg(test)]` フック（`registry/styles.rs` の `scan_tree`）: cfg(test) でないビルドでは `let s = style_value(node); out.max_s = out.max_s.max(s);`
  になり、main の `out.max_s.max(style_value(node))` と同じ。`Hook::TreeScanIgnoresRowS` は cfg(test) のモジュールの中にある。本番の挙動は変わらない。
- part 番号の固定（`table3.xml`/`table4.xml`、`rId1`/`rId2`、`First2`/`Second2`）: 元のシートの `table1`/`table2` の次の番号で、
  採番の規則が変わらない限り決まった値になる。preview と live の順の一致を見るには名前の固定が要るので、妥当。採番の規則を変える PR は
  このテストも直すことになるが、それは意図した検出。
- `mutant_tree_scan_ignoring_row_s_is_killed` は `VERIFY_TREE_COUNT` を panic 時に戻さないが、テストは各スレッドで走り値は thread-local なので、
  他のテストに漏れない（既存の U1 のテストと同じ書き方）。
- `a_copied_row_style_refuses_appends` の拒否について、`Err ⇒ byte-identical` は見ていない。既存の拒否経路で、この PR の範囲外。
- CI: 全ジョブ緑。同じファイル（`registry/styles.rs`、`mutant_hooks.rs`、`copy_sheet_tests.rs`）に触る open PR は無い。

## Findings
### m1（Minor）: `scan_tree` の壊し方のうち 2 つが、比較を切ると捕まらない
- 根拠: 上の表。`c/@s` の `trim` を外す変異（`s=" 3 "` を読まない）と、`sheetData/row` の外の `c/@s` を読まない変異は、
  `VERIFY_TREE_COUNT` を切ると `ooxml-xlsx` の lib のテストが全部通る。テキストのスキャン（`scan_sheet`）はどちらも数えるので、
  `scan_tree` が最大値を小さく見積もり、ダングリング参照を見逃す。今は比較の panic だけが捕まえている。
- 修正案: `row_styled_book` と同じ形の fixture を、`<c r="A1" s=" 3 ">` のものと、`mc:AlternateContent` の中の `c s="3"` のもので足し、
  `style_the_copy` が `DanglingReference { cellXfs, 3 }` を返すことを見る（必要なら `col style="3"` も）。follow-up でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
