# PR #983 レビュー（Opus, round 1）

対象: fix/docxjs-ragged-rows @ d244805180d270786f819630bf07142f76c0433c

## 結論（先に）
upstream に合わせる方針（widest-row の grid、短い行を埋めない、列の外に落ちる vMerge の carry は拒否）は正しく、
2 つの demo は CI の harness で一致している。ただし ooxml-docx の既存テストが 2 件落ちていて CI の Rust ジョブが赤い。
ほかに、ADR-0011 の表の規則と食い違う点と、main では通る 13 万行の表が型のない `RangeError` で落ちる退行がある。
converged: no（Blocker 0 / Major 3 / Minor 4 / nit 0）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: ooxml-docx のテスト 2 件が落ち、CI の `test, clippy, codegen --check` が赤い
- 根拠: `cargo test -p ooxml-docx --test tables` で `create_table_refusals_are_atomic`（tables.rs:807-808。
  2 列の grid に 1 セルの行を `InconsistentGrid` と期待しているが、今は `Ok`）と
  `decorated_table_atomic_refusals`（tables.rs:974-975。`column_widths.pop()` で列が 0 になり、`InvalidValue` が返る）が落ちる。
  CI のジョブ 164543576696 でも同じ 2 件が落ちている。PR 本文には「Local: `cargo test -p ooxml-docx ...`」を通したとあるが、通っていない。
  `--no-fail-fast` で回すと、ooxml-docx と ooxml-docx-wasm で落ちるのはこの 2 件だけ。
- 修正案: 807 行目のケースは「短い行は受け付ける」に変え（例: 3 セルの行で `InconsistentGrid`）、975 行目は幅の広い行で
  `InconsistentGrid` になる形にする。本文の「Local」欄を実際に通したものに直す。

### M2（Major）: ooxml-docx の `insert_table` の規則が変わったのに、ADR-0011 は「行は grid をちょうど覆う」のまま。作った表は §7 のどの操作でも拒否される
- 根拠: docs/adr/0011-docx-phase2-structure.md の「ADR-0038 G3a」の note に「A row must cover exactly the grid ...
  otherwise insertion returns `InconsistentGrid`」とあり、§7 の本文にも「All table operations require a consistent grid」とある。
  この PR は `TableSpec::validate` を `col > len` に緩めたので、Rust と Python の呼び出し側すべてで短い行の表を書けるようになった
  （docx-JS の層に限らない）。書いた表を `read_grid`（tables.rs:339 `col + after != cols.len()`）はどれも拒否するので、
  `insert_rows` / `delete_rows` / `insert_column` / `delete_column` / `merge_cells`（どれも `locate_table` を通る）は `InconsistentGrid` になる。
  どれも書き込む前に読むので拒否で出力は変わらず、壊れたファイルにはならない（クリーンな拒否）。`cell_at`、`set_cell_text`、`table_grid_columns` は
  `read_grid` を通らないので、そのまま使える。同じクレートが、自分で書いた表を編集できない状態になる。
  ADR-0038 の note には書いてあるが、規則を持つ ADR-0011 には書かれていない。
- 修正案: どちらかにする。(a) ADR-0011 の G3a note と §7 に「insert_table は短い行を受け付ける。その表は §7 の操作では
  `InconsistentGrid` になる」と書き、拒否されることを確かめるテスト（insert_table の後に `insert_rows` を呼ぶ）を足す。
  (b) 短い行には `w:trPr/w:gridAfter` を書き、§7 の不変条件を保つ。ただし upstream の出力とは違う形になる。
  (b) は owner の判断が要るので、この PR では (a) にするのが小さい。

### M3（Major）: 行の多い表が、main では通るのに型のない `RangeError` で落ちる
- 根拠: `grid()`（normalize.mjs:1199）と `countBreaks` の見積もり（normalize.mjs:738）が
  `Math.max(...rows.map(...))` を使うので、引数の数が V8 のスタックの上限を超える。1 セルの行を 130,000 行持つ表
  （`new Table({ rows: Array(130000).fill(row) })`、plan は 13.1 MB で 16 MiB の上限より小さい）で `toPlan` を呼ぶと、
  PR では `RangeError: Maximum call stack size exceeded` になり、main では `ok`。200,000 行でも同じになる。
  `DocxJSCompatError` ではないので、拒否の約束（コードとパスの付いたエラー）も破っている。
- 修正案: 両方を `rows.reduce((m, r) => Math.max(m, width(r)), 0)` にし、10^5 行規模のテストを 1 つ足す
  （テストは `toPlan` だけで足り、wasm は要らない）。

### m1（Minor）: `withoutExtraStoryParagraphs` の「表の直後」という条件が、どのテストでも確かめられていない
- 根拠: scoreboard.mjs の `|| v.at(-2)?.t !== 'tbl'` を消す変異を入れても `packages/docx/test/docxjs/*.test.mjs` は 16 件すべて通る。
  その変異のもとでは、段落で終わるヘッダーに付いた余分な空段落（表とは関係ない実際の差）も `TRAILING_EMPTY_PARAGRAPH` で隠れてしまう。
  適用範囲は `sections[n]` の配列の値（header/footer の各種）だけで、残りは `same`（除外した id 以外は完全一致）で比べているので、
  ほかの場所の差は隠れない。
- 修正案: harness.test.mjs に `up = story([para([text('a')])])`、`ours = story([para([text('a')]), para([])])` で差が残るケースを足す。

### m2（Minor）: 列の外に落ちる carry と、明示した `columnWidths` を超える行は upstream と違って拒否する（安全側）
- 根拠: upstream は `columnIndexToRootIndex(..., true)`（table-row.ts:170-193）で、短い次の行の**末尾**に CONTINUE を入れる。
  たとえば `[a, b, c(rowSpan 2)]` の次が `[x]` なら、CONTINUE は列 2 ではなく列 1 に付く。ours はこれを
  `INVALID_VALUE rows[1].children` で拒否する（while を抜けたときに `pending` が空でない）。`columnWidths` を超える行は、
  upstream はそのまま書き、ours は拒否する。どちらも拒否で、黙って違う出力にはならない。ADR の note にも書いてある。
  短い行の carry は、Rust の `validate`（上の行にその列が無ければ `InconsistentGrid`）でも、wasm の `check_restarts`
  （次の行にその列が無ければ `vMerge` のパスで拒否）でも拒否される。
- 修正案: なし（記録のみ）。demo で要るようになったら別の Issue にする。

### m3（Minor）: main と ADR-0038 の末尾で衝突している。#978 はもうマージ済み
- 根拠: `git merge-tree HEAD origin/main` の衝突は `docs/adr/0038-docxjs-compatible-api.md` の 1 件だけ。
  `normalize.mjs` と `tests/plan.rs` は自動で merge できる。note と PR 本文の「du13, PR #978, is open」は古くなった。
- 修正案: main を取り込んで ADR の末尾を両方残す形で解き、文言を「#978 merged」に直す。M1 が完了したかどうかを書くのは
  owner が決めることなので、この PR では書かない（今の文言は、M1 が完了したとは言っていない）。

### m4（Minor）: 書いた短い行の表が Word で開けるかを、仕様と実機で確かめた記録がない
- 根拠: CT_Row は `gridBefore`/`gridAfter` も、セルの数が grid に満たない行も禁じていない（スキーマとして妥当）。upstream docx は
  同じ形を出していて、広く使われている。このマシンには LibreOffice が無く、レンダリングは確かめていない。
- 修正案: owner の Office 確認（~01-10）の項目に、ragged-rows の 2 つの demo を入れる。

## 判定
converged: no（Blocker 0 / Major 3 / Minor 4 / nit 0）
