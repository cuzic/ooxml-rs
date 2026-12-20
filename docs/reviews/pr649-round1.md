# PR #649 レビュー（Opus, round 1）

対象: fix/xlsx-rename-column-calcchain @ c00fbe5117ef7f9b56a91a6520cdc594cc8c96e3

## 結論（先に）
calcChain を part ごと消す判断は ADR-0003 §4.3 と一致し、ほかの「式を値にする」API（`plan_cell_writes` の unshifted 経路、行列・シート操作）とも同じである。
Journal 側は、replay・truncate の全切断点・epoch をまたぐ場合・同じ見出しを 2 回変える場合・途中で save する場合のどれでも、calcChain の有無が逐次呼び出しと一致した（プローブ）。
ただし、修正が呼び出し側の継ぎ当てになっている。同じ根本原因（identity map だと `unshifted = false` になること）によって、
見出しが shared formula の master のときに hand-off も飛ばされ、壊れたファイルが `Ok` で書かれる（M1）。
converged: no。

## 前ラウンドの解消状況
初回（関連: PR #634 round 1 が #636 を見つけた。その指摘はこの PR で直っている）。

## Findings

### M1（Major）: identity map が `unshifted` 扱いにならないため、calcChain 以外も抜けている。shared master の見出しを改名すると、主のない shared member が残ったファイルを `Ok` で書く
- 根拠: `plan_cell_writes`（`edit.rs` L1057）の `unshifted = edit.is_none()` は、identity map（`Shift::Insert { at: 0, count: 0 }`）でも false になる。
  そのため、`formula_set_changes`（#636）だけでなく、shared group の hand-off（L1153 `if unshifted && let Some(fid) = target`）も行われない。
  プローブ: `sales_base` の `E1` を `<f t="shared" ref="E1:F1" si="0">"h"&amp;(COLUMN()-4)</f><v>h1</v>`、
  `F1` を `<f t="shared" si="0"/><v>h2</v>` にして `rename_table_column("Sales", "h1", "h3")` を呼ぶ。
  結果は `Ok` で、`E1` は `<c r="E1" t="s"><v>3</v></c>` になる。`F1` には `<f t="shared" si="0"/>` が残るが、`si="0"` の master はもう無い。
  普通のセル書き込みなら §4.2 の hand-off で F1 が新しい master になる。Excel ではこのファイルの修復が必要になる。
  この挙動は PR より前からあり、この PR の差分は触っていない。しかし #636 と原因が同じで、
  PR 本文の「a plain cell write over a formula already does this」という前提（identity map の書き込み = 普通の書き込み）が、ここで成り立たない。
- 修正案: 根本原因を共有コードで直す。`WriteIndexMap` が恒等写像のときは `plan_cell_writes` で unshifted として扱い、
  `formula_set_changes`・hand-off・`check_remove_part` を通常の経路に任せる。そうすれば `table_rename.rs` の継ぎ当てと `chain` の `pub(crate)` は要らなくなる
  （ただし、依存先の集計が `invalidate` と二重にならないか確かめる）。
  それが重すぎるなら、最低限、見出しが shared master のときは `TableHeaderCell` で拒否し（Err ⇒ byte-identical のテスト付き）、Issue を立てる。

### m1（Minor）: 新しい拒否が記録されておらず、テストも無い
- 根拠: calcChain を消せないブック（例: `workbook.xml.rels` に別の型の関係 `Type="http://example.com/x" Target="calcChain.xml"` がある）では、
  式の見出しの `rename_table_column` が、main では `Ok`（古い calcChain が残る）だったのに、この PR で
  `Err(Core(RegistryRefused { reason: Remove(RelationshipTypeNotAllowed …) }))` になる。プローブでは、出力は byte-identical のまま（`apply_writes_with_insertion` の `remove_parts` は適用前に検証している）で、同じ呼び出しをもう一度しても同じ `Err` になった。
  普通の書き込みの拒否（`RemovePartRefused`）と同じ扱いで、挙動としては正しい。しかし AGENTS.md が求める、拒否の記録と Err ⇒ byte-identical のテストが無い。
  Journal 側は append を受け入れ、save で `Internal` になる。普通の書き込み（`B1` に `set_string`）も同じなので、これは前からある挙動。
- 修正案: ADR-0031 の note に拒否を 1 文足し、`a_refused_formula_header_rename_changes_nothing` にこのケースを加える。

### m2（Minor）: `Deferred` の除外がテストで守られていない
- 根拠: 手書き変異 A（`if header_formula && self.policy != CalcPolicy::Deferred` を `if header_formula` にする）は、
  `journal::tests::tables` の 23 件すべてを通った（生き残った）。除外を外すと、shadow が append の時点で calcChain を消してしまう。
  これは ADR-0024 C3 の「Deferred は書き込み時に calcChain の手順を踏まない」に反する。save の出力は変わらないので、oracle では検出できない。
- 修正案: 式の見出しの改名を append した直後に、`j.shadow()` がまだ calcChain を持っていること（`calc_chain.is_some()` か part の存在）を確かめる 1 行を足す。

### m3（Minor）: 「record を true にしても oracle 1 が通った」は判断の根拠にならない。truncate や 2 回目の改名の固定ケースも無い
- 根拠: `p_calc_chain`（`predicates.rs` L1196）は「calcChain が残っているのに式の集合が変わった」だけを検査する。
  P は ADR-0024 の許される差として calcChain を比較しない。そのため、Journal 側が calcChain を余分に消しても、oracle 1 は原理的に検出できない。
  record を `true` にしても通るのは当然で、record を `false` にしたことの正しさは何も示していない。
  record を `false` にする正しい根拠は、§5 の record の定義と、R3 が見出しの carried content mark から正味の式集合の変化を見つけることにある。
  後者はプローブで確かめた。次の操作列のすべてで、逐次と Journal の calcChain の有無が一致し、truncate の全切断点で、Journal を切った結果と新しく開いた Journal が同じ save を出した:
  `[rename_col h1→h3, rename_col h3→h4]`、
  `[A8=5, rename_col h1→h3, H1=SUM(Sales[h3]), rename_col h3→h1, A7=1]`、
  `[rename_col, rename Sales→Sxy, rename_col]`、
  `[rename_col h2→h7]`（式でない見出しでは calcChain が残る）、
  途中で save してから改名と式の書き込みをする場合。
  見出しを「式→文字列→式」と書く経路は、API が見出しへの式の書き込みを拒否する（`TableHeaderCell`）ので存在しない。
- 修正案: ADR note と PR 本文の「oracle 1 holds either way」を、上の根拠に書き換える。
  上の 1 本目と 2 本目を、truncate の切断点を回す形で `tables.rs` に固定ケースとして足す。

### n1（nit）: テストのコメントは「同じセルへの普通の書き込み」だが、実際は `B1` に書いている
- 根拠: `a_formula_header_rename_removes_the_calc_chain` の `cell_mut(0, 1)` は `B1`（`ROW()`）で、`E1` ではない。
  `E1` に `set_string` すると見出しの同期書き込みになるので、`B1` を選んだこと自体は妥当。
- 修正案: コメントを「another formula cell」に直す。

### n2（nit）: `CellWritePlan::chain` を `pub(crate)` にすると、「`chain` が Some なら `check_remove_part` を通っている」という plan の不変条件が、型で守られなくなる
- 根拠: 今の唯一の書き手（`table_rename.rs`）は `check_remove_part` を呼んでいない。安全なのは、`apply_writes_with_insertion` の `remove_parts` が適用前にもう一度検証しているからにすぎない（m1 のプローブ）。
  `apply_writes`（`registry_done = false`）の経路で同じことをすると、step (i) の `pkg.remove_part` が失敗し、poison に頼ることになる。
- 修正案: M1 を根本で直せば不要になる。継ぎ当てを残すなら、`plan.remove_calc_chain(&self.pkg, path)?` のように検証込みの crate 内メソッドにする。

## 設問への回答
1. part ごと消す判断: ADR-0003 §4.3（「entries are not maintained」、代替案 4 の却下）と、`plan_cell_writes` の L1241、`sheet_ops/mod.rs`・`grid.rs`・`copy_sheet.rs` の `remove_parts` と一致する。正しい。
2. `Deferred` で消さないこと、record を `false` のままにすること: どちらも妥当で、プローブの全条件で逐次と一致した。テストの穴は m2 と m3。
3. 式でない見出しでは calcChain が byte 不変（PR のテストと、プローブの `rename_col h2→h7`）。Err ⇒ byte-identical: 既存の拒否と新しい拒否（m1）の両方で成り立つ。
4. `pub(crate) chain`: n2。#648 も `edit.rs` に触れる（L1382、`rows: None`）が、`git merge-tree` で衝突は無かった。
5. 生成器: 足さなくてよい。Base は固定で、`Tq0` の見出しは文字列であり、API は見出しへの式の書き込みを拒否する。生成器が式の見出しに届くには、Base の種類を増やす必要があり、費用に見合わない。固定ケースに m3 の 2 本（truncate 込み）を足し、M1 の shared master を加えれば足りる。

## 手書き変異
- A: `&& self.policy != CalcPolicy::Deferred` を外す → `journal::tests::tables` は全件通過（**生き残り**、m2）
- B: `let header_formula = true;` → `a_string_header_rename_keeps_the_calc_chain` が落ちる（**殺された**）
- PR の変異（`plan.chain.clone_from` を外す）は、PR 本文によれば `a_formula_header_rename_removes_the_calc_chain` が落ちる。再実行はしていない。

## 範囲外の観察（PR #634 の経路、Issue を推奨）
`sales_base`（見出しは文字列）で `[rename_col h1→h3, rename_col h3→h1]` に oracle 1 をかけると、
Journal 側で `dimension: sheet 0: no cell differs, yet Some("A1:E8") is not the Base's Some("A1:C8")` になって落ちる。
見出しが式でないので、この経路はこの PR で変わっていない（`header_formula` が false）。
見出しが正味で Base に戻ったときに、C5 の dimension の拡張が残る問題と思われる。

## CI（読んだだけ）
@ c00fbe51 の時点: Rust の `test, clippy, codegen --check` と Python binding (windows) は実行中。ほかはすべて成功。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）
