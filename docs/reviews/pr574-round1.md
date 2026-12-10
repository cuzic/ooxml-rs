# PR #574 レビュー（Opus, round 1）

対象: perf/xlsx-registries-deletes-styles @ 5bc655d1606cb89f9d5869d7492150edf4e4c94d

## 結論（先に）
規則「削除したものがすべて registry の最大値より**真に小さい**なら、新しいスキャンと同じ」は、registry が持つ
3 つの値（`max_ref[cellXfs]`、`max_ref[dxfs]`、`next_numfmt`）のどれについても成り立つ。最大値を持つ要素が残るからである。
穴は「削除したものを全部集めきれているか」の側にあった。スキャンが読むのに `StyleUses` が読まないテキストを 3 つ見つけた
（calcChain の削除、行・セルの `extLst` に入れ子になった `c`/`row`、削除でつながって新しくできるテキスト）。
どれもスキーマ上ありえない入力で、影響は次の `numFmtId` の選び方（どちらも一意で、ファイルは妥当）か、
範囲内の `max_ref` だけである。Journal の保存は `refresh_styles_registry` で作り直すので影響を受けない。
#554 round 1 の m1/m2 と同じ等級の Minor とした。
insert の既存バグ（strip が `<v>numFmtId='900'</v>` を消してもスタイル registry を保持する）は main で再現し、この PR で直っていて、テストで固定されている。
**converged: yes**（Blocker 0 / Major 0 / Minor 3 / nit 0）。

## 前ラウンドの解消状況
（round 1）

## 確かめたこと（指摘なし）
- **規則の健全性**: `Styles::activate` が package 全体から読むのは、census シートの `s`/`style` の最大値、全 XML part の
  `numFmtId`/`dxfId`/`DxfId` の最大値の 3 つだけ。ほかの値はすべて styles part から読む。styles part が消えたり
  stage されたりした場合は、`part_text` が `opaque` にする。`max_ref` の fonts/fills/borders も styles part から読む。
  `numFmtId <= 163` は下限 164 に吸収される。`n + 1 < next_numfmt` は `n < max` と同じ意味になる。
  手書き変異でこれを `n < next_numfmt`（最大値と等しい値の削除でも保持する）に変えると、`a_delete_keeps_…` と
  `a_strip_that_clears_…` が落ちる。
- **memo の `max_ref`（書き込みで上げない）**: 古くて**低い** memo でも、規則が誤って保持することはない。
  セッションが書いた `s` は、削除されると memo 以上の値になるので、registry は落とされる。また、セッションが書いた値は
  いつも `count` 未満なので、`push` のぶら下がり判定（`m >= count`）の結果は新しいスキャンと同じになる。
  memo が古くて**高い**場合（最大値を持つセルをセッションが上書きした場合）に効くのは、もともとぶら下がった `s`
  があるときの拒否（安全側）だけで、これは main からある性質である。ただし、この PR で delete が registry を
  作り直さなくなったので、その状態が前より長く続く。
- **属性値の decode**: `RawNode::attr` は decode 済みの値を返す（`&#57;` は 9）。`scan_sheet` の
  `normalized_value` と一致する。
- **書き換えの往復**: `grid.rs` は行・セルと features の開始タグを `preserve_attribute_spelling` で書くので、
  シフトで書き直した属性が、スキャンするテキストを増やしたり減らしたりしない。
- **removed / rewritten の網羅**: features で消えるノードはすべて `add_node` を通る（`remove_node` の分岐は 1 つにまとまっている）。
  定義名と `#Sheet!` 関係ターゲットの書き換えは `record` を通り、`report.rewritten` に入る。グリッド delete で
  workbook 以外の part を stage したら `opaque` になる。`delete_sheet` は `closed_set`、その rels、workbook rels、
  stage したすべての part（app.xml を含む）の旧テキストを読む。`add_replaced` は、増えた場合を `opaque` にする。
  手書き変異で `report.rewritten` のループを外すと、`a_delete_keeps_…` が落ちる。
- **(b) 文字列**: 8 つの op の strip はすべて `invalidate` → `strip_cells` を通る。`strip_cells` は `scan_sheet` と同じ
  trim で `t="s"` を数え、strip したセルは残るので、二重に数えることがない。`rename_table`/`rename_table_column`
  も同じ `invalidate` を通り、`commit_table_rename` で `lower_kept_refs` する。chart sheet の add も同じ。
  `strips_lower_the_kept_string_count_exactly`（4 つの綴り × 3 ポリシー）は通る。
- **既存バグの判定**: main（b021778d）で、`<c t="str"><f>CELL("filename",A1)</f><v>numFmtId='900'</v></c>` に
  `insert_rows(5,1)` と `insert_cols(5,1)` を StripDependentCaches で実行すると、スタイル registry は保持されたまま
  新しいスキャンと食い違う（`next_numfmt` 901 対 164）。続く `NumFormat` の書き込みは live 側で `numFmtId="901"`、再オープン側で
  `"164"` になり、バイトが違う。KeepStaleCaches と Deferred は一致する。main の `keep_effective` も strip では
  スタイルを落とさないので、add_sheet と rename_sheet にも同じバグがある。この PR ではどれも落とすようになり、
  `a_strip_that_clears_scan_text_drops_the_style_registry`（insert_rows/insert_cols/add_sheet/rename_sheet/delete 系、
  3 ポリシー、バイト比較つき）と `mutant_forgetting_the_stripped_values_is_killed` で固定されている。
  等級は Minor 相当（ID の選び方だけで、ファイルは妥当）。
- **テストと変異**: `journal::tests::keep`、`journal::tests::rebase` は 129 本すべて通る（debug、`--all-features`）。
  oracle 12 と 13（`oracle12*` と `bisim`、既定の件数、release、`--all-features`）の 20 本も通る。
  PR に書かれた 4 種の変異フックを確認し、加えて手書きの変異 2 つが落ちることを確かめた（上記）。
- **干渉**: #276（copy_sheet）が `sheet_ops/mod.rs` と `grid.rs` に触れる。copy は `Keep::NONE` に落ちるので、
  意味の衝突はない。ただし `Change` のフィールドが変わる（`exact_refs` が消え、`style_removal` と `scan_staged_for_styles`
  が増える）ので、取り込み時にテキストの衝突が起きうる。

## Findings

### m1（Minor）: calcChain を削除しても、その旧テキストを読まない
- 根拠: grid delete（`grid.rs` の `registry.remove_parts(… calc_chain …)`）と `delete_sheet`（commit の closure 内の
  `plan.remove_parts(pkg, &[cc], …)`）は calcChain を消すが、`StyleUses` に入れていない。
  プローブ: calcChain に `<c r="A1" i="1" numFmtId="900"/>` を置き、数式行を `delete_rows(0,1)` で消す
  （`delete_sheet` でも同じ）。StripDependentCaches と KeepStaleCaches でスタイル registry が保持され、
  スキャンと食い違い（`next_numfmt` 901 対 164）、次の `NumFormat` の書き込みのバイトが再オープン側と違う。
  Deferred は calcChain を残すので一致する。ADR note の「every part the op stages」はこの削除を含んでいない。
- 修正案: calcChain を消すときは `removal.add_part(calc_chain)` を呼ぶ（または `opaque` にする）。
  あわせて、プローブと同じケースを `style_cases` に足す。

### m2（Minor）: 未編集の行・セルの経路は、入れ子の `c`/`row` の `s` を読まない
- 根拠: `StyleUses::add_removed` は、span から読む経路で、行自身と**直下の**要素の `s` しか見ていない。
  `scan_sheet` は、SML 名前空間の `c`/`row`/`col` なら深さに関係なく数える。編集済みの経路（`add_node`）は再帰するので、
  2 つの経路で結果が違う。
  プローブ: 行 1 に `<extLst><ext uri="{X}"><c xmlns="…/main" s="3"/></ext></extLst>` があり、A1 が `s=1`、A2 が `s=2` のとき、
  `delete_rows(0,1)` を実行すると 3 ポリシーとも保持され、`max_ref[cellXfs]` は 3、スキャンは 2 になる。セルの `extLst` に
  入れた `<row s="3"/>` に `delete_cols` を実行しても同じ。どちらも値が `count` 未満なので、次の書き込みのバイトは一致した。
- 修正案: span の生テキストに `scan_sheet` を通して `max_s` を取る（スキャンと同じ規則になる）。
  または、`add_style_attr` を子孫全体に適用する。

### m3（Minor）: 削除によって「新しくできる」スキャンテキストを見ていない
- 根拠: `StyleUses` が集めるのは消える側だけである。`add_replaced` は増えた場合を `opaque` にするが、grid delete の
  シート本体にはそれに当たる確認がない。
  プローブ: `<sheetData>numFmtId='<row r="1">…</row>9000'<row r="2">…</row></sheetData>` に `delete_rows(0,1)` を実行する。
  削除前は `'` の間に `<row …>` があるので数値にならない。削除後は `numFmtId='9000'` がつながって現れる。
  3 ポリシーとも保持され、`next_numfmt` は 164、スキャンは 9001 になり、次の `NumFormat` のバイトが違う。
  sheetData の中に空白以外のテキストがある、スキーマ上ありえない入力でしか起きない。
- 修正案: 行の親（`sheetData`）や features のコンテナに、空白以外のテキスト子がある場合は `opaque` にする。
  または、編集したシート part について、前後のテキストの最大値を `add_replaced` と同じ方法で比べる。
  後者は大きなシートで費用がかかるので、前者で十分である。

## Open questions への意見
1. **値ごとのカウント**: 今は入れないほうがよい。得られるのは、最大値と等しい値を消す delete を保持できることだけである。
   代わりに、すべての書き込み・`dump`・oracle 12/13 の比較に状態が増える。実際のブックでは、最大の xf 番号を
   見出し行など多くのセルが共有することがあるので、効果はゼロではない。ただし、落としたときの費用は 1 回の再スキャン
   （PR の計測で数百 ms）なので、計測で頻度が示されるまで見送るのがよい。
2. **書き込みで memo を上げる**: 単独では勧めない。上げても、セッションが最大値を持つセルを上書きして最大値が下がる場合は
   追えない（カウントが要る）ので、`dump` がスキャンと一致する保証にはならない。そのうえ oracle 12/13 の比較対象が変わる。
   今の「memo は下限で、ぶら下がり判定に効く範囲では結果が変わらない」という性質（上の「確かめたこと」）を ADR note に
   一文で書いておくのがよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
