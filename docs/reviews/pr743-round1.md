# PR #743 レビュー（Opus, round 1）

対象: impl/opx-sheet-reads @ d6cad07bd0e43ada17bdfe1813b671083a237d55

## 結論（先に）
G-R2–G-R4 の読み取りは、確定済みの shadow（`settle` 後）から読み、`to_bytes` を変えず、未知のシートで `Err` を返してもバイトは同一のまま。読みの中身（`<col>` を展開しない、`r` の無い `<row>` の続き番号、`state` が無ければ `Split`）も保存された XML と openpyxl 3.1.5 の解釈に合う。
ただし、公開 Rust 型 `ColumnRange`/`RowDimension` が **1 始まり**で、ADR-0023 の「Rust の座標は 0 始まり」とクレートの他の API に反する（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: `ColumnRange.first/last` と `RowDimension.row` が 1 始まりで、Rust 公開 API の 0 始まりの規則に反する
- 根拠: ADR-0023 L215「Rust coordinates stay 0-based」。同じクレートの対になる API はすべて 0 始まり:
  `Worksheet::set_column_width(first, last, …)`／`set_row_height(row, …)`（layout.rs L1197–1238）、
  `column_layout(column)`（L1150）、`RowPageBreak.min/max`（L15、XML は 1 始まりだが 0 始まりで返す）、
  `Journal::first_free_row`（0 始まり。binding が `first_row` で +1 している）。
  同じ PR の `Pane.top_left_cell` も 0 始まりの `CellIndex` なので、1 つの PR の中で基準が混ざっている。
  `column_ranges` の結果をそのまま G-W3 の setter に渡すと、Rust 利用者は 1 列（1 行）ずれた場所に `Ok` で書く。
  公開型として一度出すと直しにくい。
- 修正案: Rust では `first`/`last`/`row` を 0 始まりで返し（`<col>` の `min - 1` など）、binding の `column_dimensions`/`row_dimensions` で +1 して 1 始まりの `min`/`max`/`row` にする（`first_row` と同じ）。in-crate テストの期待値（`(2, 2, …)`、`row: 2`、`first == 4`）と doc コメントも直す。`min="0"` のように不正な値は、0 始まりにしたときのアンダーフローを避けるため `checked_sub` で拒否するか読み飛ばす。

### m1（Minor）: `Split`/`FrozenSplit` と `state` の無いペインを試すテストが無い
- 根拠: Rust テストも pytest も `frozen` のペインしか読まない（`sheet_read_journal` の `FreezePanes(1, 2)`、fixture `57523.xlsx`）。`if state == PaneState::Split { (0, 0) }` を消す変異や、`"frozenSplit"` の腕を `Frozen` にする変異は、どのテストでも落ちない。binding の `"split"`/`"frozenSplit"` の文字列にも検査が無い。AGENTS.md の「新しいコードを壊す変異を 1 つ以上落とす」は、xSplit と ySplit の入れ替えでしか満たしていない。
- 修正案: `<pane xSplit="2400" ySplit="1200" topLeftCell="C5"/>`（state 無し → `Split`、counts 0、top_left は C5）と `state="frozenSplit"` の手書き worksheet で 1 ケースずつ足す。pytest でも state 文字列を 1 つ確かめる。

### m2（Minor）: ADR-0039 §7 の名前 `row_heights` と実装の `row_dimensions` が違い、ADR に記録が無い
- 根拠: ADR §7 G-R3 は `row_heights(sheet) -> Vec<(row, height, hidden)>`。PR は `Journal::row_dimensions` と binding の `row_dimensions` を足した（binding 名は openpyxl に合わせたと読めるが、Rust 名も変えている）。PR 本文に名前を変えた理由が書かれていない。
- 修正案: どちらかに揃えるか、ADR-0039 に post-acceptance note（公開名と 0/1 始まりの扱い、M1 の結果）を書く。

### n1（nit）: ペインは `workbookViewId="0"` のビューから読むが、openpyxl は最初の `sheetView` を読む
- 根拠: `pane()` は `view_by_id(sheet, 0)` を使う。openpyxl の `ws.freeze_panes` は `ws.views.sheetView[0].pane.topLeftCell`。最初のビューの `workbookViewId` が 0 でないファイルでは、ここだけ `None` になる。ooxml-rs の writer（`freeze_panes`）と揃っているので意図どおりかもしれないが、doc コメントに openpyxl との違いを 1 行書いておくとよい。

## 確認したこと（問題なし）
- セッション状態: `with_sheet` は `broken` の確認と `settle()` の後に shadow を読む（既存の `used_range` と同じ形）。`merged_ranges` は sheet context から読み、構造編集（rebuild）の後は編集したシートの context が読み直される。
- 無変更: in-crate テストと pytest の両方で、読んだ後の `to_bytes` が読む前と同一。未知のシート（名前・index）で `Err` になり、バイトも同一。
- `<col>` の範囲を展開しない（ADR §5 の「範囲は先頭の文字をキーに 1 エントリ」と合う）。`<cols>` が複数あっても全部読む。
- `r` の無い `<row>` は直前の行の次として数える。`ht` か `hidden` を持つ行だけを返す（openpyxl は `s` だけの行も返すが、G-R3 の範囲外）。
- `top_left_cell` は state によらず返すので、openpyxl の `freeze_panes` getter（state を見ずに `topLeftCell` を返す）を compat 層で再現できる。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
