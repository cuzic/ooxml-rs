# PR #667 レビュー（Opus, round 1）

対象: perf/xlsx-census-from-tree @ 4fe692ceb8f10724547163746e45f0b485f6c788

## 結論（先に）
木の walk とテキストの走査がずれる経路は見つからなかった。clean・非 detached で `Original(source_id)` の木は、
`read_part` と同じバイトを同じ quick-xml の復号（`xml_content`・`normalized_value`・同じ実体の表・DTD 拒否）で
解析したものなので、census の 2 つの走査は一致する。detached の木を walk する判断も正しい（`read_current` は
dirty と同じく `serialize()` を返し、`escape_text`/`escape_attr` は `\r`・`\t`・`\n` を文字参照で書く）。
`save_with` で検証を切る件は、変異で作られた「clean だが source と食い違う木」が原因で、本物の不具合は隠していない。
指摘は Minor 2 件。converged: yes。

## 前ラウンドの解消状況
（round 1。`docs/reviews/pr651-round1.md` の item 2（B）がこの PR。core API を足さない形で入っていることを確認した。）

## 確認したこと

**1. 木を歩く対象の選び方（`census_tree`）**
- `Package::rev_of` が `Original` を返すのは Raw か「Parsed・clean・非 detached」だけ。`read_current` が原本 entry を
  返す条件と同じ。木の `source_id` がその entry と一致するとき、木は `read_part` のバイトの解析結果になる（#658 の議論）。
- `Edited` の木（dirty、または detached）は `read_current` が `d.serialize()` を返す。dirty の walk が以前から頼っていた
  議論と同じ。`escape_text` は `& < > \r`、`escape_attr` は `& < " \t \n \r` を参照で書くので、再解析しても値は木と同じになる。
- 解析の等価性: `xml/parse.rs` と `census::scan_sheet` は同じイベントを同じ関数で復号する（Text/CData は
  `xml_content(Implicit1_0)`、属性は `normalized_value`、`GeneralRef` は同じ 5 実体と文字参照、DocType は拒否）。
  重複属性の拒否（`with_checks(true)`）も同じ。属性の照合は、`cell()` のストリーム側が生のキー（接頭辞なし）、
  木の側が `QName("", ..)` なので、接頭辞付き属性（`x:vm`）はどちらでも無視される。
- `empty` の扱い（木の側は「子が無く、span が無いか自己終了」）が違っても、結果は変わらない。`c` はどちらでも
  一度だけ `finish_cell` され、`row`/`f`/`v` の `empty` は子が無いときにしか効かない。
- `defer` 付きで開いた Package を `from_package` に渡した場合でも、`children()` が遅延展開するので正しい（速さだけの話）。
- プローブ（コミットしていない。`census.rs` に一時テスト。同じバイトから `XmlDocument::parse_with` した木の
  `scan_parsed_sheet` と `scan_sheet` を `census_dump` まで比較）: BOM、タグ間と `<f>`・`<v>` 内の CRLF、単引用符、
  `&amp;` `&#13;&#10;` `&#x41;`、CDATA（`B<1`）、`<f>` 内のコメント、`cm="\t1"`（未知の cm で block）、`row r=" 2 "`、
  `mc:AlternateContent` の中の `c`、接頭辞付きの SML（`x:worksheet`…）と既定名前空間の混在、`x:vm`、`<v></v>`、
  自己終了の `row`、`r` の無い `c`（MissingReference）、`ref` に CRLF を含む shared（Err）、`mc:Choice` 内の `<f>`（Err）。
  すべて結果（Ok/Err の文言・cells・index・vm・implicit・block）が一致した。

**2. `VERIFY_CENSUS_TREE` の比較**
- `Result` の `Debug`、`cells`、`census_dump`（index、vm、implicit refs、block、bx）を文字列で比べており、census の
  slice として足りている。dirty の walk も比べるので、以前より検査は強い。

**3. `save_with` で検証を切る件**
- 検証を入れたまま `the_round_9_m1_shape_across_a_table_rename` を回すと、save の rebase で
  `xl/worksheets/sheet1.xml`（`Original(ArchiveId(..), entry 6)`、dirty false）について、木には G1 の
  `ROWS(INDIRECT("Sales[h1]"))`（cache あり）があり、テキストには無い、という差で panic した。
- 原因は `restore_cell`（`snapshot.rs`）: `TableNoEpoch` で epoch が閉じないため、rename が木を作り直した後に
  rename 前の snapshot の node（と `allows_clean` の marks）で G1 を戻し、祖先の dirty を消す。その結果、木は clean だが、
  G1 の node は source の span と違う。直列化は span をそのまま書くので、出力と木がずれる。本番では epoch がこの戻しを
  止めるので、変異でしか起きない（`TableNoEpoch` は oracle 1 で killed のまま）。PR 本文の「save の出力が shadow の木と
  違う」は結果としては正しいが、根は「clean な木が source と食い違う」こと（m2）。
- この PR で census は「clean な木 == その source」という不変条件にも依存するようになった（#658 の copy と同じ条件）。
  旧経路では、この食い違いが起きても census は出力のテキストに合っていた。今は木に合う。ただし、その食い違いは
  それ自体が出力の不具合なので、新しい危険は増えていない。

**4. 計測と出力バイト**
- phase の差（census 1 回あたり約 0.4 s）は合計の差と合う: Journal append は census 2 回（fork と finish）で約 0.8 s、
  save+rebase は 1 回で約 0.4 s、sequential は約 0.3〜0.4 s。開始時の負荷が 4 未満で、交互に 3 回ずつなので読める。
- census は書き出されないので、出力は変わらない。`the_fast_paths_write_the_old_bytes` と `the_census_walks_clean_trees`
  （旧経路との part 比較）、PR の 18 回のハッシュ一致とも合う。

**5. 手書き変異（PR とは別。コミットしていない）**

| 変異 | 結果 |
| --- | --- |
| X1: `ScanElement::Tree` の `cell()` で `cell.vm = false`（木の walk だけ vm を落とす） | **killed**（lib 全体で 5 件。`rebase::a_rebased_shadow_equals_a_fresh_open_on_every_fixture`、`rebase::dynamic_arrays_across_saves_are_rebased`、`row_move::the_plan_edits_update_the_moved_entries` など。5 件とも #655 の検証の panic） |
| X2: `census_tree` の `Original(id) if id != doc.source_id() => None` を `Original(_) => None` にする（rebase 後の clean な木を walk しない） | **survived**（`--lib census` の 17 件、`the_census_walks_clean_trees` を含む）→ m1 |

**他の open PR との干渉**: #664（`journal/tests/tables.rs` と ADR-0031）とは `git merge-tree` で衝突しない。
#664 のテストは table rename の後のセッションのセルを扱う（rename が sheet を再解析する経路）ので、
後からマージする側は、`VERIFY_CENSUS_TREE` の下で CI を回し直すこと（PR 本文のとおり）。

**CI**: レビュー時点で `test, clippy, codegen --check` は pending、ほかは緑。

## Findings

### m1（Minor）: rebase 後の clean な木（`Original`）を walk することをテストが固定していない
- 根拠: 変異 X2 が `the_census_walks_clean_trees` を通った。このテストは `walked > 0` しか見ず、その数はコピーの
  detached な木（`Edited`）だけで満たされる。PR 本文では一時プローブで 3 種類を確かめたとあるが、テストには残っていない。
  save の rebase の census（2,600 ms 側の改善の元）が黙って旧経路に戻っても、出力は正しいので何も落ちない。
- 修正案: Journal セッションで `to_bytes` の後に rebuild が走る区間の `CENSUS_FROM_TREE` の増分を測り、
  `part_rev` が `Original` の木を 1 回以上 walk したことを assert する（あるいは kind 別のカウンタ）。

### m2（Minor）: `save_with` は 2 つの sheet mutant の両方で検証を切っている。理由の説明も根本とずれている
- 根拠: `save_with` を `Some(m)` で呼ぶのは `TableNoEpoch` と `TableRenameNoRecord`。検証で落ちるのは前者だけで、
  後者の検証まで切る理由は無い。コメントと PR 本文は「mutant の save は shadow の木と違う」と書くが、実際は
  上の 3 のとおり、`restore_cell` が source と食い違う node を clean にする。
- 修正案: `VERIFY_CENSUS_TREE.replace(m != Some(SheetMutant::TableNoEpoch))` に狭め、コメントを「`TableNoEpoch` は
  rename 前の snapshot を戻して clean にし、木が source と食い違う（本番は epoch が止める）」にする。
  ADR-0031 の note に、census も「clean な木 == source」に頼るようになったことを一文足すとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
