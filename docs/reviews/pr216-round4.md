# PR #216 レビュー（Opus, round 4）

対象: impl/xlsx-ej-j1e @ dc95fdc93973df480ce845a682f7006a65f73f0f

## 結論（先に）
round 3 の M1〜M3 はすべて挙動で解消を確認した。main（#218）と合流した head はビルドでき、CI の `test, clippy, codegen --check` も緑。
oracle 4 は緩すぎず（round 3 の負例と新しい 10 個のプローブのうち、ADR-0014 の行の粒度で許されるもの以外は落ちる）、厳しすぎもしない（2000 ケースを 3 回、すべて green）。
`SetSheetState` の行が対象のシートに絞られていない点だけ Minor として残す。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`expected()` は #218 の op を網羅し、シート単位の op（break、pane、selection、zoom/gridlines/RTL、view display、sheet state、シートとブックの保護）は `adr14_rows` の行で判定する。
  part を書く op（sparkline、note、threaded comment、image、table）と `Unsupported` は `panic!("oracle 4 does not cover …")` で明示的に除外。
  生成器の `barrier_op` は `kind % 24` の 0〜23 がすべて対象の op に対応し、除外した op は出さない。除外した op を作る `oracle1.rs` の生成器は `expected()` を呼ばない（`expected(` の呼び出しは `history.rs` の 641 行と 886 行だけで、どちらも生成器の op か固定ケースの op）。
  したがって CI のテストからパニックには届かない。除外は PR 本文の M1 の節と `allowed.rs` のコメントに書かれている（J1g への割り当ては designer の決定どおり。下の n1 を参照）。
- M2: 解消。`plan` は F の merge/merge_clearing が隠すセルを `hidden` に積み、Single と Write の両方の前置書き込みのガードに使う。
  round 3 の縮小ケースは `pre_writes_skip_cells_a_merge_in_f_hides` として固定され green。`OOXML_J1_CASES=2000` を 3 回（シードはランダム）回してすべて green（各 15〜18 秒）。
  unmerge で隠れが解けた後も前置書き込みを省くのは、ケースを減らすだけで安全側。
- M3: 解消。`cols`・`conditionalFormatting`・`dataValidations` の `Subtree` は、ADR-0014 の定数（`COLUMNS`、`ADD_CF`/`ADD_CF_FIRST`、`REMOVE_VALIDATION` の x14 の行）と、range テキストで絞った `per_range` の行に置き換わった。
  列は `col_ranges` に重ならない Base の `col` がバイト単位で残ることを別に検査する。round 3 の 3 つのプローブは `locality_rejects_changes_to_untouched_base_entries` で落ちる。

## 確認したこと
- 共有した `tests/common/adr14_rows.rs`: 定数は `allowed_diff.rs` から取り除いたものとテキストで一致（`pub` を除いて diff が空）。
  `p4.rs` の変更（`AnySheet`、`Named`、`StripCells`、`RowTags`、`P!X` のセル指定、空パス）は追加だけで、既存のテストが使う行やセル指定の意味は変わらない。
  `allowed_diff`・`phase1_formulas`・`phase1_fixtures`・`phase4`・`phase4_part2` は release ですべて green（`allowed_diff` の負例 `a_sibling_change_fails_the_oracle` と `a_disallowed_change_inside_an_allowed_path_fails_the_oracle` も含む）。
  手書きの変異（`adr14_rows::MERGE` を `mergeCells` の `Subtree` だけにする）で `allowed_diff` が 1 件落ちることも確かめた。共有の行は既存のテストで守られている。
- journal テスト（release）: `barrier::mutant_replay_canonical_range_is_killed` 以外は green。この 1 件は round 3 と同じく PR が触っていない `barrier.rs` の release 限定の失敗（CI は debug で緑）。
- `cargo xtask codegen --check` は手元でも通る（PR は生成物に触れない）。CI の `test, clippy, codegen --check (Rust 1.99)` は run 46592748456 で pass。
- 他の open PR は `tests/common/p4.rs`・`adr14_rows.rs`・`allowed_diff.rs`・journal の `allowed.rs`/`history.rs` に触れない。
- 緩すぎないか（Journal の出力を手で書き換えて `locality` に渡す、`oracle_workbook("A1:C5")` から）:

| op | 書き換え | 結果 |
| --- | --- | --- |
| `Zoom(150)` | `sheetView` に `showRuler="0"` を足す | 落ちる |
| `FreezePanes(1,1)` | `sheetView` に `tabSelected="1"` を足す | 落ちる |
| `FreezePanes(1,1)` | `pane` の `state` を `split` に | 通る（ADR-0014 の `PANES` は `pane` を `Subtree`。行どおり） |
| `merge("E1:F1")`（view の op なし） | `sheetView` に `pane` を足す | 落ちる |
| `ProtectSheet`（Sheet1。Base の Sheet2 に `sheetProtection`） | Sheet2 の `hashValue` を変える | 落ちる |
| `ProtectSheet` + `UnprotectSheet` | 同上 | 落ちる |
| `ProtectSheet` | Sheet2 の `sheetProtection` を消す | 落ちる |
| `ProtectWorkbook` | Sheet2 の `hashValue` を変える | 落ちる |
| `SetSheetState(Hidden)` を Sheet2 に | `workbook.xml` の **Sheet1** の `sheet` に `state="hidden"` | **通る**（m1） |
| `AddRowBreak(3)` | 余分な `brk` を足す | 通る（`BREAKS` は `brk` の `Create`。round 3 と同じく粒度の話で指摘にしない） |
| `Cols{E, Width}` | Base の B 列の `style` を変える | 落ちる |

## Findings

### m1（Minor）: `SetSheetState` の `sheets/sheet` の行がどのシートにも効き、op が触っていないシートの表示状態の変更が oracle 4 を通る
- 根拠: `allowed.rs` の `if state { x.push(p4::workbook("sheets/sheet", Kind::EditAttrs(&["state"]))) … }` に `.only` が無い。
  Sheet2 を隠す op の出力で、Sheet1 の `<sheet>` にも `state="hidden"` を足したものが `Ok`（上の表）。
  ADR-0014 の表にこの op の行は無く、oracle 4 が独自に足した行なので、狭めるのは PR の側でできる。生成器はこの形の誤りを作らないので CI の挙動には影響しない（テストの穴）。
- 修正案: op ごとに `.only(&[("name", Val::Is(<そのシート名>))])`（または `sheetId`）を付け、上のプローブを `is_err` の固定ケースにする。follow-up でよい。

### n1（nit）: PR 本文の除外の記述が J1g を名指ししていない
- 根拠: M1 の節は「Follow-up.」で終わる。designer の決定では J1g に割り当て済み。また 19 行目の「Not covered: … barrier ops」は、今はシート単位のバリア op を扱うので古い。
- 修正案: 本文を「sparklines/notes/threaded comments/images/tables は J1g」に直し、19 行目を part を書く op に限る。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
