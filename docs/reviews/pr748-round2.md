# PR #748 レビュー（Opus, round 2）

対象: test/journal-dt1-dt4 @ f6539823cd6d577b97ac50c3c691b26a84be7880

## 結論（先に）
round 1 の M1 と m1–m5、n1 はすべて直っている。追加の行は挙動で確かめ（手書き変異 4 つのうち 3 つが該当行で落ちる）、新しい期待値は ADR-0024 の引用と合う。
`r1/write_partly_noop` → `(Accepted, Full("value"))` は凍結したバグではなく、§7.1 の R1・R2 と Snapshot の定義から導かれる正しい結果。
新しい Blocker/Major は無い。Minor 1（content restore の行が restore の効果を出力で見ていない）と nit 1。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`r2/formula` → Full("formula")、`r2/inline` → Full("inline")、`r2/content_only` → Content の 3 行。C1 `=A1*2`、D2 inline `il` は `oracle_workbook` で確認。content restore の変異が落ちる（下の「変異」）。
- m1: 解消。`r1/write_partly_noop` は `R1AnyCell` を、`r1/missing_cell_style0`（B9 は存在せず、col B は `style="1"`）は `R1MissingAsNoop` を、それぞれ単独で殺す。`r1/write_all_noop` → Skipped も追加。
- m2: 解消。数式セル C1 への `remove_formula` と、その 2 回目の行。理由はコメントにある（引用の細部は n1）。
- m3: 解消。part A の state 0/1/4 の offset が 0/1/2 なので、どの lit も 3 つの fixture に当たる。part B に Sensitive × style 8 種（index99・named は拒否、他は Accepted）。行数 60 + 69。
- m4: 解消。前置き op（`observe`）と DT-4 の再実行は、拒否で panic する。
- m5: 解消。DT-4 が part 名の集合を比べる（`drive` 側は未変更。round 1 の案は「`drive` も同じでよい」で任意だったので残してよい）。
- n1: 解消。`step_gen` が structural / sheet op を回し、モジュール doc に DT-3 の前提を書いた。

## (a) `r1/write_partly_noop` の期待値（独立に判定）
`write_cells([(A2, 2), (J10, 5)])`、Oracle fixture。A2 の Base 値は 2。
- §7.1 R1: 複数 op の呼び出しは「全 op が no-op のときだけ丸ごと skip、そうでなければ全 op を apply」（round 9 m5）。J10 は存在しないので (a) で no-op にならない → 呼び出しは applied（Skipped ではない）。
- Snapshot の定義（Glossary、§4.4）: 「その cell を対象にする最初の applied な呼び出しの前の node」。A2 はこの呼び出しの対象なので、書き込み前（値 2、`s` 無し）の snapshot を取る。
- §7.1 R2: 「applied な呼び出しの後、その対象ごとに」snapshot 状態に戻っていれば full restore。A2 は内容も `s` も snapshot と同じ → full restore、`content_kind` は value。J10 は None snapshot と presence が違うので restore されない。
- §7.1 R1 の注記（「同じ値の書き込みは長さ 1 の revert」「R1 は R2 が restore するものだけを skip する」）とも整合する。R1 が A2 だけを skip しない代わりに R2 が A2 を Base の node に戻すので、出力は R1 があってもなくても同じ。
- よって `Full("value")` が仕様どおり。作者が最初に予想した `Nothing` の方が誤り（それは R2 が partly-applied 呼び出しの no-op 対象を見ない、つまり R2 の「each of its targets」に反する実装を意味する）。

## (b) 新しい期待値の引用
- `r2/formula`・`r2/inline`（§7.1 R2、§4.4 の内容の比較）: 合う。
- `r2/content_only`（§7.1 R2 の content restore、R1 (c)）: 合う。9 を挟む理由（無いと最後の 2 が R1 (c) で skip）も正しい。
- `r1/write_all_noop`（R1 (a)–(c)）、`r1/write_partly_noop`（R1 の whole-call、R2 の each target）、`r1/missing_cell_style0`（R1「missing cell は no-op にしない」、round 5 M1）: 合う。
- `remove_formula/formula_cell_again`: 結論は round 1 の判定どおり受け入れるが、引用の一部がずれている（n1）。
- Sensitive × style の拒否 2 行: 他の fixture の同じ行と同じ拒否で、`Pair::step` が逐次側と突き合わせる。

## Findings

### m1（Minor）: `r2/content_only` は restore が出力に効くことを確かめていない
- 根拠: content restore の分岐（`journal/mod.rs` の `RestoreStyle::Current` の `restore(...)`）を `Ok(())` に変え、`stats.content` の加算は残す変異で DT-1 が通る。
  A2 は平文の数値なので、apply した node と「snapshot の node + 現在の `s`」が同じバイトになり、この行は stats の計数でしか content restore を見ていない。
  content restore が出力を変えるのは cache が戻る数式セル（§7.1 R2「the cache comes back」）。
- 修正案（follow-up でよい）: 数式セル C1 で同じ形の行（`num(C1, 9)` → `Font(true)` → `Revert`）→ `(Accepted, Content)` を足す。上の変異で cache の有無が P か `finish_live` に出るはず。

### n1（nit）: `remove_formula` の 2 回目の引用
- コメントと `EXPECT` の doc は「§7.1 R1 last sentence」を挙げるが、その文は **missing** cell の conditional op の話で、存在する C1・A2 には当てはまらない。
  支えになるのは §7.2 step 4（「R1 が skip した cell」と「conditional op が left alone にした cell」を別に数える）と、C1 の plan が対象を持たない実装（`edit.rs` の left alone、`report.is_empty()`）。
  R1 は出力に効かない最適化（§7.1 の注記）なので、Skipped でも Accepted でも仕様には反しない。この行は実装の選択を固定している、と書くのが正確。
- 修正案: 引用を §7.2 step 4 に寄せ、「R1 (c) を文字どおり読めば skip もありうるが、出力は同じ」と一言添える。

## 変異（手書き、DT-1 だけを回して戻した。heavy.sh、負荷平均 14.7）
| 変異 | 結果 |
| --- | --- |
| content restore を `RestoreStyle::Snapshot` で行う（M1） | 落ちる（`finish` の P 比較、`tests/mod.rs` の "P differs"） |
| content restore を行わず `stats.content` だけ数える | **通る**（m1） |
| `R1AnyCell` を常に on | 落ちる（`row dt1/r1/write_partly_noop: outcome`） |
| `R1MissingAsNoop` を常に on | 落ちる（`row dt1/r1/missing_cell_style0: outcome`） |

## その他の確認
- 手元: `cargo test -p ooxml-xlsx --all-features --lib oracle1::table`（DT-1、DT-4 ほか）通過。
- CI はレビュー時点で実行中（マージ前に全緑を確認すること）。
- 変更は `oracle1/table.rs` だけ。同じファイルに触る open PR は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
