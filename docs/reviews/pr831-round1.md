# PR #831 レビュー（Opus, round 1）

対象: test/xlsx-826-copy-gen @ 23c94e2d1da9203097a4c2d9504e49b8d71ea242

## 結論（先に）
m2 の「content_seq スキップは等価」は、`write_back`・`close_epoch`・`copy_inputs`/`copy_marks`・truncate・save の各経路を読む限り正しく、反例は作れなかった。
`Where::Copy` の位置の追跡は、ブロック単体では正しい。焦点のテストは、位置の解決を誤る変異と、構造操作の向きを誤る変異の両方を見張っている。
`sheet2 → sheet` の置き換えは値が変わらない（`usize::from(bool)`）。Blocker・Major は無い。converged: yes。
Rust の test/clippy/codegen ジョブは、この時点で未完了。compaction・bisim・ledger_j2・fast の floor は、マージ前にこのジョブで確かめる。

## 前ラウンドの解消状況（#825 round 1 の follow-up、#826）
- m1（生成の偏り）: 解消。コピー元（1/4 で `Sheet1`）と位置（1/4 で 1・2 番目）を揺らし、1/2 で `Cp` の行・列の挿入・削除を引く。Cq への書き込みは引かないが、Issue の案の範囲は満たす。
- m2（スキップの要否）: 解消。等価と判断してコメントを書き、oracle 1 の `cache/flag` 節の限界を `predicates.rs` に書いた。

## 確かめたこと
- **m2 の等価の根拠**（コードを読んで確かめた）。スキップするのは「tracked にも carried にも `content_seq` が無い」セルで、このとき次が成り立つ。
  - tracked だけのセル: `write_back` が `content_seq = None` にするのは、P が `base_p` と等しいとき、復元したとき、内容が生のまま等しいときだけ。スタイルだけの書き込みは内容を変えず、直前の値を残す。
    このとき formula-ness は `base_p.is_formula()` と同じ。
  - carried のセル: `close_epoch` は `content_seq` を `t.content_seq.or(prev.content_seq)` で引き継ぐ（消えない）。後の epoch で None なら、どの epoch でも内容が P で動いていない。
    `base_formula` は最初の epoch の値なので、Base の formula-ness と等しい。
  - コピー（Cp、Cq）: `copy_inputs` は、内容マークが無いコピー元のセルに `content = false` と、コピー元の `base_formula` を渡す。そのセルの内容は、上の 2 つにより `base_formula` と同じ formula-ness になる。
    コピーのコピーも同じ理屈で、帰納的に成り立つ。
  - truncate（`truncate.rs` の fast 経路）: 戻したセルの `content_seq` を消してから再適用する。save・replay（rebase）: tracked と carried をすべて消す。
  - 何も変わらない Clear・RemoveFormula（R1）: `write_back` を通らない。
  - Commit（`commit.rs:512–541`）も同じスキップと同じ `base_formula` の取り方をする。仮に差があっても、Journal の 2 か所は同じ判定になる。
  - 手で反例を探した。スタイルだけの書き込みでセルを作る、共有数式の master の付け替え（content_written で named でない）、epoch をまたぐスタイルだけのマーク、の 3 つ。どれでも formula-ness は基準と同じだった。
- **`Where::Copy` の位置**: `SheetG { kind: 8, which: source, name: position }` は、`source = which % n` と `position = name % (n + 1)` に解決する。`n ≥ 2` なので、`name` が 0..=2 なら位置はそのまま。名前は `COPY_NAMES[name / 5] = "Cp"`。
  コピーの後のコピー元の位置は `source + (position <= source)` で、挿入によるずれと合う。ブロックの中に、シートの並べ替えや削除は入らない。
  焦点のテストは、各ブロックで `sheet_names().nth(position) == Some("Cp")` を確かめ、`sheet_id(position)` のセル・構造操作のログを数える。
  floor `on_placed ≥ 3` は、位置 2 に固定して解決する変異を捕まえる。
- **機械的な置き換え**: `sgen_s` は `usize::from(sheet2 && at % 3 == 0)`、`table.rs` の `st` は `usize::from(sheet2)`、`mutants.rs` の 2 行は `false → 0` と `true → 1`。
  どれも元の `usize::from(self.sheet2)` と同じ値になる。`mutants.rs` の `SheetG { kind: 9, which: 106, name: 54 }` の後の行削除も、引き続き sheet 1 を狙う。`sgen_s` が引く値の数も変わらない。
- **手元のテスト**: `journal::tests::{oracle1, copy}` は 115 passed / 0 failed / 3 ignored（既定シード、debug、`--all-features`）。
- **CI**: Rust 以外のジョブは緑（Python windows と libreoffice はまだ）。`test, clippy, codegen --check` は未完了。
- **他の open PR**: `journal/tests/oracle1.rs`・`structural.rs`・`predicates.rs` に触る open PR は、この PR のほかにない。

## Findings

### m1（Minor, follow-up 可）: 大きなケースに差し込まれたブロックでは、`Where::Copy` が `Cp` 以外を指しうる
- 根拠: ブロックは `focused_case_s` で任意の位置に差し込まれる。その前の通常のコピーの腕（`name < 5` のとき名前は `"Cp"`）が `Cp` を作っていると、ブロックのコピーは名前の重複で拒否される。
  同様に、前の操作でシートが増えている場合もある。このとき `Where::Copy(pos)` と `StructOp { sheet: pos }` は、その位置にある別のシート（`Sheet1`、`Sheet2`、追加したシートなど）に当たる。
  floor の `"copy writes"` と `"structural on the copy"` は生成された `GenOp` を数えるので、この目減りは見えない。焦点のテストはブロック単体で回すので、ここは見ない。
  #825 の `Sheet3` から引き継いだ性質で、この PR で悪くはなっていない。`the_copy_writes_land_on_the_copy` が腕そのものの検出力を守っているので、follow-up でよい。
- 修正案（follow-up）: ブロックのコピー名を、通常の腕と重ならない名前（`COPY_NAMES` の外）にする。または、`Resolver` でブロックのコピーが記録されたかを数え、floor にする。

### n1（nit）: `formula_changed_among` のコメントは、carried の場合の一段を省いている
- 根拠: コメントの「内容は P でスナップショットと等しい」から「formula-ness は `base_formula` と同じ」を導くには、carried のセルでは `close_epoch` が `content_seq` を消さずに引き継ぐことが要る（スナップショットは後の epoch のもので、`base_formula` は Base のもの）。
- 修正案: 「carried の `content_seq` は `close_epoch` で引き継がれ消えないので、後の epoch のスナップショットも Base と同じ formula-ness」と 1 句足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）。マージは Rust の test/clippy/codegen ジョブが緑になってから。
