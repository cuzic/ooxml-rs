# PR #645 レビュー（Opus, round 2）

対象: fix/xlsx-print-refs-invalidate @ 110080bb（round 1 以降: b16561fd、dd73701d（main の取り込み）、110080bb）

## 結論（先に）

round 1 の Major 2 件は、owner 決定（2026-12-19、拒否を増やさない）のとおりに塞がった。拒否で落ちる経路（反復計算、`vm` セル、
UTF-16 の part、読む式あり／なし、名前の新設・削除）の出力は、main の出力とバイト単位で同一で、どれも `Ok` だった。
早く抜ける条件（m4）は、別名・`_xlnm.` の大文字・引用符付きのシート名・別名の連鎖のどれでも古い値を残さなかった。
残りはテストの穴と note の 1 文で、すべて Minor。**converged: yes**。

## 前ラウンドの解消状況

- M1（全 part の走査による新しい拒否）: 解消。印刷範囲では走査を省く。UTF-16・DTD・壊れた XML の part があっても `Ok` で、
  出力は main と同一（下のプローブ）。
- M2（反復計算などでの新しい拒否）: 解消（owner 決定の (B)）。`invalidate` が `Err` なら、以前と同じ `Change`
  （workbook part だけ、strip・`fullCalcOnLoad`・記録なし）に落とす。
- m1（doc）: 解消。`set_print_references` の doc に無効化とフォールバックを書いた。
- m2（ADR-0009 の note）: 解消。
- m3（チャートの `S!Print_Area`）: note に「as before; follow-up」と書いた。follow-up のまま。
- m4（費用）: 計測を ADR-0031 の note に書いた（14.2 → 22.8 ms）。早く抜ける分岐を足したが、テストがそこを通らない（m1 下記）。

## 確かめたこと（プローブはコミットしていない）

- **main との出力の比較（重点 1）**: main（merge-base）と PR に同じプローブを入れ、`set_print_references` の後の `to_bytes()` を比べた。
  ケースは、`iterate="1"` と `INDIRECT("B1")`、`iterate="1"` と `ROWS(Print_Area)`、`vm="1"` の読む式、UTF-16 の `customXml/item1.xml`、
  読む式なし、`_xlnm.Print_Area` の新設、`Print_Titles` の削除（空リスト）。それぞれ、先にセルへ書き込む（graph を作る）場合と
  書き込まない場合の 14 通り。**14 通りすべてバイト同一で、`Result` も同じ `Ok(())`**。
- **フォールバックが飲み込む範囲（重点 1）**: 飲み込むのは `invalidate` の `Err` だけ。`check_editable`、`check_defined_name_edit`、
  lens の失敗、`commit` / `finish`（poisoning を含む）の `Err` は、今までどおり返る。main の `set_print_references` は
  範囲の文字列を検証しない（文字列をそのまま `definedName` に入れる）ので、「不正な範囲」や「無いシート」の `Err` は
  もともと無い。`invalidate` は main では呼ばれなかったので、そこでの `Err` を `Ok` にしても、main で `Err` だった呼び出しが
  `Ok` になることはない。`invalidate` が失敗前に触るのは `change`（捨てて作り直す）と `self.pkg` の parse キャッシュだけで、
  graph は `match` の前に戻している。
- **早く抜ける条件（重点 2）**: graph を作った後（書き込みの後）と作る前の両方で、`ROWS(MyPA)`（`MyPA` = `S!Print_Area`）、
  シートスコープの `MyPA` = `Print_Area`、`MyPA` = `S!_xlnm.Print_Area`、連鎖（`Two` = `MyPA`）、`ROWS(_XLNM.PRINT_AREA)`、
  `ROWS('S'!Print_Area)` を確かめた。PR ではどれも `Cell::value()` が `Empty`、保存で `<v>` が消え、`fullCalcOnLoad` が付く。
  graph の有無で `xl/workbook.xml` は変わらなかった。根拠: 接頭辞の無い `Print_Area` は env で解決されないので `Everything`
  になり、`has_everything` で早く抜けない。`_xlnm.` 付きで精確に解決される読み方は、式の文字列か別名（`before` の本文から
  `fold` で辿る）に必ず `print_area` が現れる。文字列の照合は大文字小文字を `fold` で吸収し、シートスコープを区別しない
  （過剰側）。早く抜けたときの記録 `Some(Invalidated::default())` は、マスクした graph で読む式が無いときの `invalidate` の
  戻り値（`live` が空 → `Ok(default)`、`fullCalcOnLoad` も付けない）と同じなので、Journal の replay で graph の有無が違っても
  記録は一致する。
- **Journal（重点 3）**: 逐次側が判断し、Journal は `take_structural_calc` を取るだけ。フォールバックでは
  `record_structural` を呼ばないので `calcs` は空（`a_print_reference_op_under_iteration_changes_only_the_definition` が固定）。
  フォールバックの条件（`iterate`、`vm` セル、マクロシート、読めない part）は op 時点のブックの状態だけで決まり、
  replay でも同じになる。
- **他の PR との干渉**: open なのは #646・#497・#196 で、`name_edit.rs`・`sheet_ops/mod.rs`・ADR-0009/0031 に触れるものは無い。
- **CI**: レビューした時点で Rust の `test, clippy, codegen --check`、Python binding（ubuntu・windows）、ブラウザ配布、
  libreoffice は pending。ほかは pass。

## 手書き変異（PR とは別に）

| 変異 | 結果 |
|---|---|
| A: 早く抜ける条件から式の文字列の照合を外す（`false && names.iter()…`） | `phase4::print_reference_edit_strips_the_formulas_that_read_it`（`ROWS(_xlnm.Print_Area)`、書き込みあり）で死ぬ |
| C: フォールバックを無効にする（`(print_refs && false).then(…)`） | `phase4::print_reference_edit_refuses_nothing_new` と `journal::tests::names::a_print_reference_op_under_iteration_changes_only_the_definition` で死ぬ |
| D: `Graph::has_everything` が常に `false` | **生き残る**（phase4 の 2 件、`journal::tests::{names,keep}` 48 件すべて通過）。m2 |
| E: graph が未構築でも早く抜ける（`is_some_and` → `is_none_or`） | `journal::tests` の 3 件で死ぬ |
| F: 早く抜ける分岐で `panic!` | phase4 の 2 件は通過（分岐を通らない）。`journal::tests` では oracle 1・7・14、bisim、narrow などの多数が落ちる（Journal の生成器は分岐を通る） |

## Findings

### m1（Minor）: 早く抜ける分岐を通る逐次側のテストが無い（Journal の生成器だけが通る）。書き込みありの `Everything` の読み方は、PR の op を確かめていない

- 根拠: 変異 F（分岐で `panic!`）で `phase4` の 2 件は通る（Journal の oracle は落ちるので、分岐が通ること自体は CI で守られている。ただし分岐の出力を名指しで固定するテストは無い）。`print_reference_edit_strips_the_formulas_that_read_it` の
  「no reader」の確認は書き込みなし（graph 未構築）だけで、分岐に入らない。また、書き込みあり（`write = true`）の
  `ROWS(Print_Area)`・`ROWS(Print_Titles)`・`ROWS(S!Print_Area)` は、main でも通る。セルへの書き込みそのものが、
  すべての `Everything` 式のキャッシュを strip するからだ（main のプローブで、書き込みの後は `ROWS(MyPA)` などが
  `<v>` 無しになっている）。この 3 件で、書き込みありの場合に PR の op を確かめているのは `ROWS(_xlnm.Print_Area)` だけになる。
- 修正案: 「no reader」を書き込みありでも回し、`assert_l1_except(…, &["xl/workbook.xml", <書き込んだシート>])` と
  `fullCalcOnLoad` が付かないことを確かめる。書き込みありの `Everything` の読み方は、
  書き込みの後の保存と比べる（印刷範囲の op で変わるのは workbook part だけ、など）か、`KeepStaleCaches` → strip ではなく
  記録（`take_structural_calc`）で確かめる。

### m2（Minor）: `has_everything` の判定にテストが無い（変異 D が生き残る）

- 根拠: 変異 D で全テストが通る。早く抜ける分岐の安全性は、`Everything` 式（`ROWS(MyPA)`、`MyPA` = `S!Print_Area` のように、
  式の文字列にも別名の連鎖にも `print_area` が現れない読み方）があるときは抜けない、という前提に頼っている。
  ただし、逐次側の観測では、graph を作る操作（書き込み・構造編集）がその時点で `Everything` 式をすべて strip するので、
  D で古い値が残る入力は作れなかった（ほぼ等価な変異）。費用の分岐の前提を将来壊したときに気づけない、という程度の穴。
- 修正案: Journal の記録（`calcs`）で確かめるテストを 1 つ足す。たとえば書き込みの後に `formula("C3", "ROWS(MyPA)")`
  を置き、印刷範囲の op の記録が C3 を含むこと。あるいは `has_everything` を落とした mutant hook を足す。

### m3（Minor）: ADR-0031 の note の 1 文が事実と合わない

- 根拠: 「A workbook without an `Everything` formula changes only `xl/workbook.xml`, as before」。`ROWS(_xlnm.Print_Area)`
  （精確に解決される読み方で、`Everything` ではない）だけのブックでは、PR は A1 を strip し `fullCalcOnLoad` を付ける
  （main は workbook part だけ）。テスト（4 つめのケース）もそれを求めている。
- 修正案: 「A workbook in which no formula reads a changed reference (no `Everything` formula and none names it or an
  alias of it) changes only `xl/workbook.xml`」とする。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）。Minor は CI 通過で可、または follow-up。
CI の Rust ジョブは pending のため、マージは CI 全緑を確かめてから。
