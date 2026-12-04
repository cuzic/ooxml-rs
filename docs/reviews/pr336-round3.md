# PR #336 レビュー（Opus, round 3）

対象: impl/xlsx-ej-j3e-a @ a0d9d0e173cd27e6fe376b9a0bc4964d64cfe4e9（09ae5d4d 以降はマージコミット 1 つ。round 2 の修正もこの中にある）

## 結論（先に）
round 2 M1 は直っている。点ごとの Base セルを AddChart の時点で記録する（`Pair::chart_origins`）方式に変わった。
古い位置での引き方を手で戻すと、固定テスト 2 件とプローブ 4 件が落ちる。重なる範囲の 2 つの chart、別シートの範囲、
rename と move の後、挿入と削除の組み合わせ、複数系列でも、正しい点は通り、ほかの値はすべて拒まれる。
oracle1.rs の手での衝突解消は両側を残している。Blocker/Major は無い。converged: yes（Minor 2 / nit 1）。
ただし `oracle1_with_chart_sheets` が生成ケースで 1 回落ちた（m1）。原因は main にもともとある失敗で、
chart とは関係ない。issue にし、その seed はコミットしないこと。

## 前ラウンドの解消状況
- M1: 解消。`record_chart_origins` は、受け入れられた sheet op の後に、新しい chart part の各 numRef の各 `idx` の
  Base セル（`model.id_of`。FRESH の行・列は `None`）を記録する。消えた part は忘れる。
  `chart_output_allowance` は `(part, ref の順番, idx)` でこの記録を引き、出力の `c:f` から位置を作り直さない。
  round 2 の再現手順（`delete_rows(0, 1)`）では、19 を通し、3（C2 のキャッシュ）を拒む
  （`deleting_the_first_row_of_the_chart_range_keeps_point_numbers`）。
- m1: 解消（issue #454、OPEN）。

## 変異（作者は回していない。手で入れ、コミットしない）
位置での引き方を戻した。`step_structural` で `model.apply` の後に `chart_origins` を空にして `record_chart_origins()` を
呼び直す。こうすると、記録は「その時点の出力の範囲を model で Base へ戻した位置」になり、round 2 の `base_lookup_mapped` と同じ意味になる。
- 落ちる: `deleting_the_first_row_of_the_chart_range_keeps_point_numbers`、`deleting_most_of_the_chart_range`
  （`Err("…$C$1:$C$2[0]: the Journal's 19 is not the Base cache…")`）。プローブ 4 件（重なる 2 つの chart、
  複数系列、rename+move の後の行削除、複数系列の値だけの chart）も落ちる。
- 落ちない固定テスト（`inserting_a_row_above…`、`inserting_a_row_inside…`、`deleting_a_middle_row…`、列削除）は、
  範囲の始点が生きているので、位置で引いても正しくなる。テストとしての誤りではない。殺す役は始点を消す 2 件が持つ。

## プローブ（コミットしない。`position_workbook_flat`）
各ケースで、Journal にしか無いすべての点について、正しい値は通り、ほかの 8 値（1,2,3,4,5,9,10,12,19 のうち自分以外）は拒まれる。
最後は `Pair::finish` まで通す。
- 重なる範囲: A2 を書き戻す。P1 を `C1:C3` に作り、行 0 を削除し、P2 を `C1:C3`（Base C2:C4）に作り、行 0 に挿入する。
  P1 の余分な点 19・3 は通り、P2 の点は両側で等しい。
- 複数系列（値だけ）: `Sheet2!$A$1:$A$2` と `Sheet1!$C$1:$C$4` を作り、Sheet2 に挿入、Sheet1 の行 0 を削除する。
  余分な点 4 個（12、19、3、9）が ref の順番どおりに引かれ、すべて通る。
- rename（`Sheet1`→`Zed`）と move の後に行を削除しても、記録は AddChart の時点のものなので正しく引く。
- 挿入と削除を 4 回重ねて、範囲が元の位置に戻るケース: 通る。
- AddChart の前に範囲の内側へ挿入した行: 記録は `None`。その `idx` に点を足すと、どの値でも拒まれる。
- chart sheet を削除し、行を消してから新しい chart を作る: 古い記録は捨てられ、新しい part（chart2）が記録される。
- 範囲全体の削除は両側とも `ReferenceDeleted` で拒み、何も変えない（固定テストのとおり）。
- 「Base セルが消えた点」について: AddChart の後に範囲の先頭行を消すと、Journal の 19（消えた Base C1 のキャッシュ）は通る。
  これは正しいと判断する。点は AddChart の時点の chart に属し、両側とも structural op で点を更新しない。
  その時点で C1 は Base に戻っていたので、owner decision 4 の許容に入る（round 2 の判断のまま）。
  記録の無いセル（FRESH）の点が通らないことは上で確かめた。

## Findings

### m1（Minor）: `oracle1_with_chart_sheets` が生成ケースで落ちる。原因は main にもともとある失敗で、chart とは関係ない
- `cargo test -p ooxml-xlsx --all-features --lib journal` の 1 回目で、`oracle1_with_chart_sheets` が落ちた。
  shrink 後のケース: `Case { fx: Group, ops: [SheetOp(SheetG { kind: 3, which: 0, name: 0 }), Bait(0), Content(Grid(0, 0), Revert),
  Content(Grid(0, 0), Revert), Write([(Hot(2), Number(1.0))], true), Style(Hot(0), Font(false)), Bait(0),
  Content(Grid(2, 0), Lit(Dynamic("_xlfn.SEQUENCE(3)"))), TwoHalf(Hot(1), 0)] }`
  （seed `cc 3b07fe7a20ad…`。手元の regressions に追記されたが、コミットしていない）。
  失敗: `sequential side: [cache/deps] cache: Sheet2!A1 keeps a <v> but Sheet1!C2 changed in content`（`Pair::finish`）。
- 先頭の chart を外しても、`Add` に替えても同じに落ちる。**main（411f5de7）でも** chart なしで同じ失敗になる。
  この PR の退行ではない。新しい生成器（`keyed_case_s` に chart を差し込む）が、main の既存の穴に当たった。
- 影響: CI の proptest は seed が毎回変わるので、この PR の Rust ジョブもマージ後の main も、ときどき赤になりうる。
- 修正案: 上のケースで issue を立てる（sequential 側の述語か `Workbook` の strip のどちらの穴かを切り分ける）。
  seed を regressions にコミットすると常に落ちるので、直すまではコミットしない。

### m2（Minor）: 許容は numCache の点だけを見る。categories や系列名が差のあるセルを指すと、正しい出力でも落ちる
- 再現（プローブ）: A2 を書き戻した後、`Series::values("Sheet1!$C$1:$C$4").categories("Sheet1!$A$1:$A$4").name("Sheet1!$B$3")`
  と `Series::values("Sheet2!$A$1:$A$2").categories("Sheet1!$C$1:$C$2")` で chart を作る。
  逐次側は系列 2 の categories を `c:strRef`（キャッシュが剥がれて数値が無い）で書き、Journal は `c:numRef` で書く。
  系列名の `c:strCache` も、逐次側は空、Journal は `$A$3` を持つ。`chart_output_allowance` は
  `the charts differ outside their points` で拒む。
- 安全側（誤りを通すことはない）で、生成器は `Series::values` しか引かないので届かない。
  ただ、owner decision 4 の差は numCache の点の有無だけでなく、cat の型（strRef/numRef）や strCache にも出る。
  この点を ADR-0024 の J3e-a note に書くか、生成器を categories や系列名に広げる J3e-b/c の課題として記録する。

### n1（nit）: 記録は AddChart の後のシート名と AddChart の前の model で位置を引く
- `record_chart_origins` は `self.seq.sheet_names()`（chart sheet を含む）の位置を `model.id_of` に渡す。
  model は Add/AddChart を追わない（Move だけを追う）。そのため、参照先シートより前に chart sheet を挿入すると、
  別のシートの id を引く。生成器は末尾にしか追加しない（`position: n`）ので届かない。
  固定テストは `position: 2` を使う。コメントに前提を一行書いておくとよい。

## マージ（remerge-diff）の確認
- `oracle1.rs`: 衝突はファイル末尾だけ。マージ基点からの差分を比べると、main 側の追加（`range_case_s`、
  `sequential_equals_journal_range_reads` など）も、PR 側の追加（`CHART_SHEETS` の削除、`chart_case_s`、`sheet_mutant`/`charts_ok`、
  chart の proptest）も、結果のファイルにすべて残っている（違いは空行の位置 1 か所だけ）。両側を残している。
- `mod.rs` / `sheets.rs` / `oracle_strength.rs` の remerge-diff は round 2 M1 の修正だけで、main 側の内容を落としていない。

## テストと CI
- `cargo test -p ooxml-xlsx --lib journal`（debug、a0d9d0e1）:
  `--all-features` では m1 の 1 件（`oracle1_with_chart_sheets`）が落ちた。ほかの失敗は出力に無い（件数は控えていない）。
  既定の features は 518 passed / 0 failed / 23 ignored。
- CI（a0d9d0e1）: Python binding ×2、XLSX package tests/types、docx/pptx/xlsx read-back、libreoffice は pass。
  `test, clippy, codegen --check (Rust 1.99)` はこのレビューの時点で pending。マージ前に緑を確かめること。
  m1 の seed に当たると赤になる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
