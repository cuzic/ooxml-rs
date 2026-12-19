# PR #645 レビュー（Opus, round 1）

対象: fix/xlsx-print-refs-invalidate @ addae855（f0da570c と addae855 の 2 コミット）

## 結論（先に）

#628 の修正としての中身は正しい。`Print_Area`・`_xlnm.Print_Area`・`INDIRECT("Print_Area")`・別名経由のどの読み方でも、
`Cell::value()` と `read_range` は古いキャッシュを返さず、保存でも strip され `fullCalcOnLoad` が付く。読む式が無いブックは
`xl/workbook.xml` だけが変わる（`fullCalcOnLoad` も付かない）。拒否はすべてバイト単位で無変更だった。
ただし新しい拒否は PR 本文と ADR の note に書かれた範囲より広い。全 XML part の走査が、式の有無に関係なく、
UTF-16・DTD・壊れた XML の part があるだけで `set_print_references` を失敗させる（M1）。
反復計算のブックでは、印刷範囲と関係のない `INDIRECT` や `CELL` が 1 つあるだけで拒否される（M2）。
M2 は公開 API の互換性の判断で、owner に決めてもらう必要がある。**converged: no**。

## 前ラウンドの解消状況

round 1 なので該当なし。

## 確かめたこと（プローブはコミットしていない）

- **読み取りと保存（重点 2）**: 1 枚のシートの `B1` に置いた次の式で確かめた。`ROWS(Print_Area)`、`ROWS(_xlnm.Print_Area)`、
  `ROWS(INDIRECT("Print_Area"))`、`ROWS(MyPA)`（`MyPA` = `S!Print_Area`）。`StripDependentCaches` では、
  `read_range` が `Blank` を返し、保存結果に `<v>` が無く、`fullCalcOnLoad` が付く。
  `KeepStaleCaches` では、ポリシーどおりキャッシュが残り、フラグが付く。`ROWS(S!$A$1:$A$1)` には触れず、フラグも付かない。
  別シートから読む形（`S!Print_Area`）は PR のテストが押さえている。シートスコープの取り違え
  （T の印刷範囲を変えたとき、S の自分の `Print_Area` を読む式も strip される）は過剰 strip で、安全側。
- **Journal（重点 2）**: `accept_names` はもともと `take_structural_calc` を取っていたので、記録・`read_range` のマスク・replay は
  `a_print_reference_op_strips_a_formula_that_reads_it` が round 9 M1 の形も含めて押さえている。
  Journal は逐次側の呼び出しをそのまま shadow で回す。拒否は逐次側と同じで、ログは永続化されない
  （古いログを新しいコードで replay する経路は無い）。
- **出力バイト（重点 3）**: 読む式が無いブック（`SUM(C1)` だけ、`calcPr calcId` あり）では、`xl/workbook.xml` 以外のバイトは同一だった。
  `workbook.xml` には `fullCalcOnLoad` が付かず、`definedName` の本文だけが変わった。
- **Err ⇒ byte-identical（重点 3）**: 下の M1・M2 の拒否（`IterativeCalculation`、`NameInUse`、`DtdNotAllowed`、`Xml`、
  `UnsupportedEncoding`）は、どれも `to_bytes()` が入力と同一だった。
- **`keep.rs`（重点 5）**: `keep_base` の `Sheet1!E1` = `CELL("filename",A1)`（`t="s"` のキャッシュ付き）は `Everything` 式なので、
  名前の編集で strip される。`set_defined_name` の行も `strips: true` だから、`set_print_references` が同じになるのは正しい。
  property 3（strip した `t="s"` の分だけ `refs` を下げて保持）もそのまま通る。
- **他の PR との干渉**: #644 は `sheet_ops/mod.rs` に触れるが、`git merge-tree` で衝突は無い。
- **CI**: レビューした時点で Rust の `test, clippy, codegen --check` と Windows の Python binding は pending、ほかはすべて pass。

## 手書き変異（PR とは別に）

| 変異 | 結果 |
|---|---|
| A: `commit_name_edit` の `changed` から `_xlnm.` で始まる名前を外す（組み込み名は無効化しない） | `phase4` の新しい 2 件（`…strips_the_formulas_that_read_it`、`…refuses_under_iteration_atomically`）、`journal::tests::names::a_print_reference_op_strips_a_formula_that_reads_it`、`keep.rs` の 2 件で死ぬ |
| B: `commit_name_edit` の入口の `self.structural_calc = None` を外す | 生き残る（`phase4` の print_reference と `journal::tests::{names,keep}` 47 件すべて通過）。Journal は op のたびにすぐ `take_structural_calc` するので、古い記録が残る経路が無く、実質的に等価な変異とみる。指摘にはしない |
| C: `set_print_references` が style scan の `keep` を捨てて `Keep::ALL` を渡す | `keep::a_name_the_style_scan_reads_drops_the_style_registry` で死ぬ（`keep` の配線替えは守られている） |

## Findings

### M1（Major）: 全 part の走査が、式の無いブックでも新しい拒否を生む。PR 本文と ADR の note の説明と合わない

- 根拠: `commit_name_edit` は `changed` が空でなければ（印刷範囲を変えれば必ず空でない）、`check_formulas` のために
  XML の part をすべて `parse_part` する。そのため、セルが定数 1 つだけで式の無いブックに、次の part が 1 つあるだけで、
  `set_print_references` は `Err` を返す。main ではどれも `Ok` だった。
  - `customXml/item1.xml` が UTF-16（BOM 付き）→ `Core(UnsupportedEncoding("UTF-16 (byte order mark)"))`
  - DTD を含む → `Core(DtdNotAllowed)`
  - 壊れた XML → `Core(Xml { .. })`

  PR 本文と ADR-0031 N の note は、拒否は「strip する式があるとき」の `IterativeCalculation`・`MacroSheetDependent`・
  `RichValueCell` と、`NameInUse` だけだと書いている。この経路はどちらにも書かれておらず、テストも無い。
  `set_defined_name` には前からある制限だが、`set_print_references` にとっては新しい拒否で、ADR-0031 §2.1 の趣旨
  （拒否を増やさない）にも反する。しかも、この走査が `_xlnm.` 付きの名前で捕まえられるのは、`_xlnm.Print_Area` を文字どおり書いた
  使用だけだ。チャートの `<c:f>S!Print_Area</c:f>` は捕まらない（m3）。つまり、印刷範囲にとっては効果が小さいのに、
  拒否と費用（m4）を持ち込んでいる。
- 修正案: 印刷範囲の経路では `check_formulas` の走査を省く（`commit_name_edit` に走査の有無を渡す）。
  もし走査を残すなら、読めない part は読み飛ばす。どちらにしても、この拒否の有無をテストで固定し、ADR の note を事実に合わせる。

### M2（Major、owner の判断が要る）: 反復計算のブックで、印刷範囲と関係のない `Everything` 式が 1 つあるだけで印刷範囲を設定できなくなる

- 根拠: `<calcPr iterate="1"/>` のブックに `A1 = INDIRECT("B1")` がある場合、または `CELL("filename",B1)` がある場合、
  `set_print_references` は `Err(IterativeCalculation)` を返す（バイトは無変更）。main では `Ok` だった。どちらの式も印刷範囲を読まないが、
  `Everything` 式なので依存先に入る。`MacroSheetDependent`（XLM シートの `Everything` 式）と `RichValueCell` も同じ形で出る。
  公開 API で、今まで通った呼び出しが失敗するようになる。ExcelJS 互換層（`packages/xlsx/src/exceljs.js` の
  `writePrintReferences`）では、`pageSetup.printArea` や印刷タイトルの設定が `WORKSHEET_EDIT_REFUSED` になる。
  ExcelJS 本家では起きない失敗だ。
- ADR-0031 §2.1 との関係: §2.1 の「No new refusal」は、Journal の op が逐次側の呼び出しより多く拒否しないという規則で、
  この PR でも Journal = 逐次側は保たれている。だから字面では違反ではない。ただし、この PR は逐次側の公開 API の拒否集合そのものを
  変えている。`set_print_references` を持つ ADR は ADR-0009（#397 の note「Validation refusals leave the workbook unchanged」）で、
  ADR-0031 の N の note だけで決めてよい範囲を超えている。
- 選択肢:
  - (A) この PR のまま: `set_defined_name` と揃えて、strip するものがあれば同じガードで拒否する。
    利点は、`StripDependentCaches` で古いキャッシュが保存されることが無くなること。欠点は上の互換性の後退。
  - (B) strip を試み、ガードが拒否するとき（`IterativeCalculation`・`MacroSheetDependent`・`RichValueCell`）は
    今までの経路に落とす（workbook part だけを変え、strip も記録もしない）。新しい拒否は無く、#628 は大多数のブックで直る。
    該当するブックは今と同じ挙動（古いキャッシュのまま `Ok`）になる。逐次側が同じ判断をするので Journal とも一致する。
    欠点は、名前の編集と印刷範囲の編集で扱いが分かれること。
  - (C) 今までどおり何もしない（#628 を「仕様」として閉じる）。古いキャッシュが残る問題は残る。
  - (D) seed を印刷範囲の名前を字面で含む式と動的参照（`INDIRECT` など）に絞る。`CELL` などの巻き添えは減るが、
    `INDIRECT` の拒否は残り、実装も重くなる。
- 推奨: **(B)＋M1 の修正**。#628 の目的は古いキャッシュを残さないことで、印刷範囲の設定を新たに失敗させることではない。
  (B) なら、今まで通った呼び出しはすべて通り、strip できるブックでは strip する。(A) を選ぶ場合も、M1 は直し、
  ADR-0009 と `set_print_references` の doc に拒否を書く（m1・m2）。どちらにするかは公開 API の互換性の判断なので owner が決める。

### m1（Minor）: `set_print_references` の doc が新しい挙動を書いていない

- 根拠: doc は「Validation refusals leave the workbook unchanged.」だけで、依存先のキャッシュを無効化することも、
  新しい `Err` の種類も書いていない。`set_defined_names` の doc には
  「Changes invalidate dependent caches … A use outside the formula census returns NameInUse」がある。
- 修正案: M2 の判断に合わせて、無効化と拒否を doc に書く。

### m2（Minor）: 挙動変更の note が ADR-0009 に無い

- 根拠: `set_print_references` の契約は ADR-0009（#397 の post-acceptance note）にある。この PR は note を ADR-0031 の N にだけ足した。
  AGENTS.md は、挙動変更を「該当 ADR」の note に書くよう求めている。
- 修正案: ADR-0009 に短い note を足し、ADR-0031 の note を参照する。

### m3（Minor）: チャートが `S!Print_Area` を読むと、キャッシュは古いまま `Ok` になる

- 根拠: `<c:f>S!Print_Area</c:f>` と `numCache` を持つチャートで印刷範囲を変えると `Ok` で、チャートのキャッシュは残る。
  `S!_xlnm.Print_Area` と書いた場合は `NameInUse`、ユーザー名（`S!Foo`）の場合も `NameInUse` になる。
  `check_formulas` は `fold("_xlnm.Print_Area")` と字面で比べるので、接頭辞の無い形を捕まえない。この PR より前からある問題で、
  頻度も低い。
- 修正案: follow-up で、組み込み名は `_xlnm.` の有無の両方で照合するか、この制限を note に書く。

### m4（Minor）: 費用が計測されていない

- 根拠: 見込みを書く。印刷範囲の編集は、`set_defined_name` と同じ処理をするようになった。全 XML part の走査
  （開いていない part は毎回 parse して捨てる）、`Env` の clone、`Graph::build` による graph の全体再構築である。
  N の note の S3 の計測では、同じ経路の `set_defined_name` が 138 ms、`set_print_references` が 14 ms だった。
  だから S3 の fixture では、およそ 14 → 140 ms（約 10 倍）になる見込み。graph の再構築は式の数に比例し、
  大きな `pivotCacheRecords` や描画の part を持つブックでは、走査がさらに伸びる。ExcelJS 互換層は 1 回の `pageSetup` の設定で
  最大 2 回呼ぶ。Journal では op ごとと、replay ごとにかかる。
- 修正案: M1 の修正（走査を省く）で大半は消える。残りの再構築の費用は、S3 の測定（`measure::structural_ops_cost`）を
  1 回回して PR 本文に書く。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 4 / nit 0）。M2 は owner の判断を待つ。
