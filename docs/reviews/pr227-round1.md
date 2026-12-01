# PR #227 review round 1

Claude Opus reviewed head `e2ed7b4b` under ADR-0023 U3. The read-only herdr-cocla review found no Blocker or Major.

PR #227 (head e2ed7b4b, ADR-0023 U3, #223) has no Blocker or Major found by reading the code. Worksheet::used_range and first_free_row follow ADR-0023 §3 and §4: Values counts formulas, explicit empty strings and merges with a content-bearing anchor, and ignores style-only cells; Stored delegates to stored_extent; the column variant counts merges that span the column; a full sheet returns None. Two plausible Minor findings were not confirmed: a malformed t="d" value counts as content and is never decoded, and content_extent indexes contexts[&sheet] directly. A third point is a nit: the Stored column variant can return InvalidValue. The scratch probe meant to confirm them did not compile (merge_cells is not a Worksheet method), and the result was requested before a rerun. The release measurement on 1M cells and CI were pending.

## Findings

### m1 (Minor)

crates/ooxml-xlsx/src/worksheet.rs CellRef::has_extent_content (arm CellValues::Error | String | Date)

ADR-0023 §3 says a value that cannot be decoded is an error (InvalidValue), not silently skipped, and that the content rule matches ADR-0021's `formula().is_some() || value != Empty`. has_extent_content treats every t="d" cell with a <v> as content without parsing it. Scenario: <c r="B2" t="d"><v>garbage</v></c>. used_range(Values) returns B2:B2, while CellRef::value() probably returns InvalidValue for the same cell, so the two rules disagree. Not confirmed by a probe. Suggested fix: run the same ISO-date check that value() uses, and add the case to the malformed-values test.

### m2 (Minor)

crates/ooxml-xlsx/src/worksheet.rs content_extent: `self.wb.contexts[&self.sheet].merges`

content_extent indexes the per-sheet context map directly. Workbook::rebuild_with_empty clears contexts after a structural edit and reloads only the first visible sheet. If a Worksheet handle on another sheet calls an operation that rebuilds (for example a sheet-level structural op) and then used_range(Values) or first_free_row on the same handle, the index panics instead of returning an error. Worksheet::index() uses the same expect pattern, and it is unverified whether every rebuilding path reloads the context for the handle's sheet. Other readers such as range.rs:511 (`merged_ranges`) use contexts.get(..).map(..).unwrap_or_default(). Suggested fix: use the same defensive get, or return an error, and add a test that calls used_range after a structural edit through the same handle on a non-first sheet.

### n1 (nit)

crates/ooxml-xlsx/src/worksheet.rs content_extent (Stored with a column)

first_free_row(Some(c), Stored) checks the content of merge anchors and always loads the shared-string index. A malformed merge anchor therefore makes the Stored column variant return InvalidValue, while used_range(Stored) and first_free_row(None, Stored) never decode values. This matches the letter of ADR §4 ('merge with content'). It is worth a sentence in the ADR note or a test.

## Verification

- gh pr view 227: head e2ed7b4b, base aaa5bc2a, one commit, 6 files (merge-base 6257d57a). Read the three-dot diff: journal/extent.rs, worksheet.rs (UsedRange, has_extent_content, used_range, first_free_row, content_extent), lib.rs export, tests/range_extent.rs (head only) and the ADR-0023 U3 note. Read ADR-0023 §3 and §4, oracles 6 and 8, and the U3 delivery row via git show of the merge-base.
- Code check: Values includes f, t=str with <v/>, inlineStr with <is>, t=s with any valid index and t=e, and excludes style-only cells. Number, shared-string and bool values are validated and return InvalidValue. Merges are keyed by anchor and widened only when the anchor has content. The column filter keeps merges that span the column. first_free_row returns None at MAX_ROWS and validates the column with CellIndex::new.
- Journal: used_range and first_free_row return Broken when the journal is broken, otherwise settle() and read the shadow. Content checks do not depend on cached values, so pending strips do not change the answer (ADR §3, last bullet). Workbook wrappers are deferred to #209 as the task allows.
- Performance: one pass over cells() plus a HashMap of merges per call. Shared strings use the per-generation cached item index, with no string clones. The column variant still scans every cell of the sheet (O(N)), which fits ADR m6. The PR body says the release measurement on 1M cells was still running.
- Scratch probe for m1, m2 and the merge, same-session and decode cases did not compile, because merge_cells is not a Worksheet method. The result was requested before a rerun, so m1 and m2 remain PLAUSIBLE, not CONFIRMED.
- CI on e2ed7b4b at review time: IN_PROGRESS or QUEUED.
- Scratch export, build target and the temporary pr/227 ref deleted. No project files, comments, pushes or merges.

## Follow-up reproduction

At `9fc2cc70`, opening a second worksheet, merging `D3:E8`, inserting a row, and calling `used_range(Values)` on the same worksheet handle panics because the grid rebuild cleared its context. `CellRef::value()` accepts the stored ISO-date string as `CellValue::Date`, which matches the U3 content check.


---

## Opus 追加パス（9fc2cc70、round 1 の 2 本目）

上の review（e2ed7b4b を読んだもの）と並行して、9fc2cc70 をプローブで確かめた。上の「Follow-up reproduction」の
同一ハンドルでの grid 再構築後の panic は、このパスでは見落としていた。21ed2464 の修正（`extent_index` と、
`mergeCells` を XML から読む `content_extent`、回帰テスト `extent_reads_keep_working_on_the_same_handle_after_a_grid_edit`）は
コードを読んで確認した（プローブでの再実行はしていない）。XML から読む結合は `load_context` と同じ規則
（`CellRange::parse` の `?`）なので、新しい拒否は増えていない。
21ed2464 の ADR note で `Stored` の列指定時の `InvalidValue` は記録されたが、下の m3 の「列指定ありの答え > 列指定なし」は残っている。

対象: impl/0023-u3-extent @ 9fc2cc701d8aa15f953a050f30d469cc707ae2a8

### 結論（先に）
`Values` の「中身あり」判定は `CellRef::value()` と全ケースで一致し、`Stored` は `stored_extent()` と完全に一致し、
Journal 版は settle 済みの shadow を読んで逐次の `Workbook` と一致した。読み取り後の `to_bytes` も不変。
このパスでは Blocker/Major を見つけなかった（上の panic は見落とし。21ed2464 で修正済み）。残りは、ADR §4 の文言どおりに実装した結果として `Stored` モードの列指定あり/なしが食い違う点（仕様の穴）と、
変異表の不足。converged: yes。

### 前ラウンドの解消状況
（round 1 のため無し）

### 確認したこと（プローブ。コミットしない）
- 「中身あり」の境界: `t="str"` の空 `v`、`t="inlineStr"` の空 `is`、空 sst 項目への `t="s"` は中身あり。`s` だけのセル、
  `is` の無い `t="inlineStr"`（`v` だけ）、`v` の無い未知の `t` は中身なし。いずれも `value()` の `Empty` 判定と一致。
- `InvalidValue`: 数値でない `v`、空の `v`（`t="n"`）、範囲外の sst index、sst part が無いときの `t="s"`、未知の `t`、
  不正な bool、`f` 付きで不正な cache。いずれも `Values` で `InvalidValue`、`Stored` では Ok。`t="d"` の不正値は
  `value()` と同じく検証しない（Date(raw) を返すのと一致）。sst は `shared_string_items().len()` を 1 回だけ取り、文字列を複製しない。
- 結合範囲: アンカーが空文字列の結合は広げる（A2:C9）。アンカーが style-only の結合は広げない。アンカーが保存されておらず
  メンバーにだけ値がある結合は広げない（ADR どおり）。最終行まで伸びる結合は `first_free_row(None, Values)` が `None`。
- 列指定: 途中に空白がある列は最後の行の次（B2・B9 → 9）。列 c をまたぐ、別列にアンカーのある結合も数える。
- Journal: 空文字列（sst・inline）、数式、`A1` への書き込み（C1 の cache strip が保留）、`M2:N40` の merge barrier、
  `ClearValue`（アンカーと空文字列セル）、style だけの書き込みの操作列で、各ステップごとに両 mode・6 列について
  `Journal::used_range`/`first_free_row` と逐次 `Workbook` が一致。読み取りの前後で `Journal::save` のバイトが同一。
  範囲外のシートは `JournalError::Op(NoSuchSheet)`。

### Findings
#### m3（Minor）: `Stored` モードで、列指定ありの答えが列指定なしの答えを超え、列指定ありだけ値の復号エラーになる
- 根拠: `<c r="A2" t="str"><v/></c>` + `<mergeCell ref="A2:C9"/>` で `first_free_row(None, Stored) = Some(2)`、
  `first_free_row(Some(0), Stored) = Some(9)`。結合が `A2:B1048576` なら列なしは `Some(2)`、列 0 は `None`（満杯）。
  アンカーが `<v>bad</v>` だと `used_range(Stored)`・`first_free_row(None, Stored)` は Ok なのに、
  `first_free_row(Some(c), Stored)` は `InvalidValue`（`worksheet.rs` の `content_extent` が `Stored` でも結合アンカーに
  `has_extent_content` を呼ぶ）。ADR §4 の文言（列なし = `used_range(mode)`、列あり = 「中身のある結合」を mode に関わらず数える）の
  字義どおりで、実装の誤りではないが、「列で絞った答え ≤ シート全体の答え」が `Stored` で成り立たない。
- 修正案: 挙動を固定するテスト（上の 3 ケース）を足し、PR 本文の Open questions と ADR-0023 U3 note に「`Stored` の列なしは
  `stored_extent` のみで結合を含まない」ことを明記して owner に判断を仰ぐ（`Stored` でも列なしに中身ある結合を足すか、現状を正とするか）。

#### m4（Minor）: 変異表に `first_free_row` と結合の拡大の変異が無い
- 根拠: PR 本文の表は 3 行（style-only を数える、Journal が Base を読む、数式で検証を省く）。Issue #223 の例
  「結合範囲で広げない」「最初の空き行を返す」「最終行で `None` の代わりに 1,048,576」「空文字列を中身なし」に当たる行が無い。
  テスト（`merge_anchors_and_column_gaps_determine_the_append_row`、`final_row_is_full_and_invalid_column_is_rejected`、
  `values_and_stored_ranges_ignore_the_declared_dimension` の D4/F7）を読む限り落ちるはずだが、表に記録が無い。
- 修正案: 上の 4 変異を手で入れて落ちるテスト名を表に追記する。

#### n2（nit）: 4 関数の表が `dimension` を出典として書いていない
- 根拠: `declared_bound`/`declared_range` の行が「A declared range …」だけで、`dimension/@ref` が書き手任せのメタデータで
  答えに使わないこと（ADR §3）が表から読めない。
- 修正案: Source 列に `dimension/@ref` と、`used_range(Values)` が style-only を数えないことを入れる。

#### n3（nit）: PR 本文の Verification が「in progress」のまま
- 根拠: レビュー時点で `test, clippy, codegen --check` は pending、他の CI は pass。
- 修正案: ゲートの結果で本文を更新する。

### 判定
converged: yes（このパス: Blocker 0 / Major 0 / Minor 2 / nit 2。上の review と合わせ、21ed2464 時点で未解消の Blocker/Major なし。m3・m4・n2・n3 は follow-up 可）
