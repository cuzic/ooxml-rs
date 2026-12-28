# PR #743 レビュー（Opus, round 2）

対象: impl/opx-sheet-reads @ c1a8e03c4c85e7c8f56fe4f336b3b4ef3613affe

## 結論（先に）
round 1 の M1 は直った。`ColumnRange.first/last` と `RowDimension.row` は 0 始まりになり、binding が +1 して openpyxl の 1 始まりで返す。pytest は保存された XML の `min`/`max`/`r` と比べているので、+1 を忘れる変異はそこで落ちる。
差分（a0dd30a7..c1a8e03c）で新しい Blocker/Major は無い。残りは Minor 2 と nit 1。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- M1: 解消。`min`/`max` は `checked_sub(1)` で 0 始まりにし、`min="0"` は `AmbiguousColumns` で拒否する（アンダーフローは無い）。`r="0"` の行は読み飛ばす。binding の `+1` は、`checked_sub` の後の値に足すので u32 であふれない。in-crate テストの期待値（`(1, 1, …)`、`row: 1`、`3`）と doc コメントも直っている。
- m1: Rust 側は解消。`state` の無いペイン（→ `Split`、counts 0、top_left C5）、`state="split"`、`state="frozenSplit"`（counts 4/2）を試すテストが入った。`(0, 0)` の分岐を消す変異も `FrozenSplit`→`Frozen` の変異も、このテストで落ちる。pytest で state 文字列を確かめる部分は入っていない（下の m1）。
- m2: 解消。PR 本文の「Changes vs ADR」に、`row_heights` を `row_dimensions` にしたこと、Rust は 0 始まりで binding が +1 すること、最初の `sheetView` を読むことが書かれている（AGENTS.md の「ADR の note か PR 本文」を満たす）。
- n1: 解消。`pane()` は `workbookViewId` によらず最初の `sheetView` を読む（openpyxl の `sheetView[0]` と同じ）。テストは `workbookViewId="3"` の 1 ビューで確かめている。

## Findings

### m1（Minor）: binding の `"split"` / `"frozenSplit"` の文字列にまだ検査が無い
- 根拠: `test_xlsx_opx_sheet_reads.py` L33 は `"state": "frozen"` しか見ていない。`workbook.rs` の state を文字列にする腕で `"frozenSplit"` と `"split"` を入れ替えても、どのテストも落ちない。
- 修正案: follow-up で、`state` の無い `<pane>` を持つ worksheet を 1 つ pytest で読み、`"split"` を確かめる。

### m2（Minor）: 読む側（最初の `sheetView`）と書く側の `freeze_panes`（`workbookViewId="0"` のビュー）でビューが違う
- 根拠: n1 の修正で `pane()` は最初の `sheetView` を読む。一方、既存の setter は `view_by_id(sheet, workbook_view_id)` で書く（layout.rs L337–360）。最初のビューの `workbookViewId` が 0 でなく、別に id 0 のビューもあるファイルでは、同じセッションで `freeze_panes` を書いたあと `pane()` を読んでも、書いた値が返らない。そういうファイルはまれで、読む側の挙動は openpyxl と一致している。この差分が持ち込んだものではなく、両側の基準がずれたことが表に出ただけ。
- 修正案: C1（compat の `freeze_panes` setter）で、openpyxl に合わせて最初のビューに書くかどうかを決める。決めるまでは `Pane` の doc コメントに 1 行書いておく。

### n1（nit）: `min="0"` の `<col>` が 1 つあると `column_ranges` 全体が `Err` になる
- 根拠: openpyxl 3.1.5 は `min=0` をそのまま読み込む。ここでは `<cols>` のどこかに 1 つあるだけで、シート全体の列の読み取りが失敗する（バイトは変わらないので安全側）。一方、`r="0"` の行は黙って読み飛ばしていて、行と列で扱いが違う。Excel はこういうファイルを書かない。
- 修正案: 揃えるなら、列も読み飛ばす。現状のままでもよい。

## 確認したこと（問題なし）
- `pane()` の `parsed_part(...).expect(...)` は、`column_ranges`/`row_dimensions` と同じく `with_sheet` が settle して parse 済みの part を読む。`view_by_id`（`xml_part`）を使わなくなったので、読み取りの経路から変更が可能な借用が無くなった。
- `r` の無い行の続き番号は、1 始まりの `next` で数えてから `checked_sub` している。0 始まりへの変換で `next` がずれることは無い。
- 読み取りは `to_bytes` を変えず、未知のシートで `Err` を返してもバイトが同一。この点は round 1 で確かめたテストがそのまま残っている。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
