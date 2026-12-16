# PR #603 レビュー（Opus, round 1）

対象: perf/xlsx-delete-sheet-narrow @ 4e1ba87c

## 結論（先に）
converged: no。`delete_sheet` の narrowed rebuild と `Change::views_only` は正しい。
census、行索引、context のどれも `sheetView` を読まない。旧シートから新シートへの対応と `maps_sheets` の新しい条件にも穴は見つからなかった。
手で入れた変異（views_only を既に stage 済みの part にも付ける）は `verify_narrow` で落ちた。
一方、`select_tab` の prefilter は `set_sheet_state` で以前 `Err` だった入力を `Ok` にする。
パースで拒否される 3 種類の入力で再現した。性能 PR で拒否を変えない方針なので Major とする（M1）。
prefilter は `delete_sheet` では一度も発火しないので、外しても delete の速さは失わない。

## 前ラウンドの解消状況
（round 1 のため無し。#599 round 1 の m1/n1/n2 は本文どおり入っていることを差分で確認した）

## Findings

### M1（Major）: `select_tab` の prefilter で、`set_sheet_state` の拒否が `Ok` に変わる
- 根拠: `select_tab`（`sheet_ops/mod.rs`）は、`!want`・未 stage・未パースで、生のバイト列に `tabSelected` と hazard が無い worksheet をパースしない。
  main はそこで `pkg.xml_part` を呼ぶので、パースできない part では `Err` を返していた。
  プローブ（手元のみ。`select_tab_prefilter_tests.rs` に一時的に足して、実行後に戻した）:
  `book` の 4 シートのうち `Last`（sheet4）だけに次の要素を `</worksheet>` の直前に入れ、`TAB_OFF` on/off で `outcome` を比べた。
  | sheet4 に入れたもの | delete Data | hide Data / hide Host |
  |---|---|---|
  | `<x a="1" a="2"/>`（属性の重複） | 両方 `err` | off: `err … duplicated attribute` / on: `ok` |
  | `<x:y/>`（未束縛の接頭辞） | 両方 `err` | off: `err … unbound prefix "x"` / on: `ok` |
  | 深さ 300 の入れ子（`extLst/ext` の中） | 両方 `err` | off: `err … exceeds the depth limit of 256` / on: `ok` |
  | `<broken>`、`</bogus>`（整形式でない） | 両方 `err` | 両方 `err`（"could not check … for formulas"、別の経路で拒否される） |

  ADR-0009 の note と PR 本文の Open question 3 は、depth と encoding 宣言しか挙げていない。属性の重複と未束縛の接頭辞は書かれていない。
  `delete_sheet` は、`rewrite_everywhere`（`Skipping::NOTHING`）が削除しないすべての worksheet を先に `xml_part` でパースする。
  そのため `select_tab` に来た時点で `parsed_part` が `Some` になり、prefilter は発火しない（表の delete 列も on と off で同じ）。
  つまり prefilter が速くするのは `set_sheet_state` の hide だけで、その代わりに拒否が変わる。
- 修正案: select_tab の prefilter を外す。次をまとめて削除する。
  - `select_tab` の `continue` 分岐、`scan::lacks_tab_selected`、`TAB_OFF` と `TAB_SKIPS`
  - `select_tab_prefilter_tests.rs`（delete と hide で main と同じ結果になる回帰として、`TAB_OFF` を使わない形で残すなら残してよい）
  - ADR-0009 の note「`select_tab` skips worksheets…」と、ADR-0024 follow-up 6 の (c)
  - `measure.rs` の `OOXML_TAB_OFF`

  delete では効かないので、失うのは `set_sheet_state` の速さだけ。上の 3 入力を `Err` のままにする回帰テスト（Err ⇒ byte-identical 付き）を足すとよい。

### m1（Minor）: `Change::doc` の `views_only.remove` にテストが無く、`docs.insert` の直書きはこれを通らない
- 根拠: 変異 `self.views_only.remove(part);` → no-op を入れた。`narrow`、`select_tab`、`delete`、`sheet_state`、`hide` に一致するライブラリテスト 58 件はすべて pass した（生き残った）。
  現状の delete では、`select_tab` の後に worksheet を `Change::doc` する経路は無い（後にあるのは `stage_app_xml` と `commit` だけ）。
  したがってこの変異は今のところ等価で、挙動の穴ではない。
  ただし、この行が守ろうとしている「後から stage し直された part は touched に戻る」という規則は、`docs.insert` を直接呼ぶ経路
  （`rewrite_everywhere` のテキスト経路 `sheet_ops/mod.rs` 1891 行、`grid/features.rs` 1170 行、`table_rename.rs` 406 行）
  では成り立たない。将来、`select_tab` の後にこれらが worksheet を差し替えると、census が黙って古くなる（`verify_narrow` があるのはテスト時だけ）。
- 修正案: 次の 2 つのどちらか。
  - `commit` で `views_only` の各 part について「stage する doc は `select_tab` が作ったもの」を確かめる。
  - `views_only` を `select_tab` の戻り値として `commit` の直前に渡し、途中の `Change` に持たせない。
  
  最低でも、`select_tab` の後に同じ part を `change.doc` で書き換える unit テストを 1 本足して、この行を変異で落とせるようにする。

### n1（nit）: `Change::stage` は `views_only` を見ない
`stage`（285 行）は `docs` の全キーを `touched` に入れる。`select_tab` が使われるのは `commit` の経路だけなので害は無いが、2 つの経路で規則が違う。コメントを 1 行足すか、`commit` と同じフィルタにそろえる。

### n2（nit）: `maps_sheets` は、part を持たない旧シート（`part: None`）を対応表に無くても受け入れる
`is_none_or` のため。delete は part が無いシートを先に拒否する（`missing sheet part`）ので到達しない。doc comment に「part の無いシートは対応表から外れてよい」と書くか、`is_some_and` にする。

## 重点項目の確認（問題なし）
- **views_only の正しさ**: `sheetView`／`tabSelected` を読むのは `layout.rs`（ビュー API。都度 tree を読む）と `sheet_ops` だけで、
  census（`census.rs`）、`SheetIndex::build`（`index.rs`。`sheetData` の子の位置と grid の配置）、`load_context`（merges、tableParts、rels、pivots、queryTable）は読まない。
  - select_tab は既存の `sheetView` の属性を足すか消すだけで、要素は増やさない（`sheetViews` が無ければ何もしない）。そのため、`SheetIndex` が持つ `sheetData` の子の位置は変わらない。
  - stage されるのは clone なので、apply 後の tree の node 構造も同じ。持ち越す状態にバイト位置（span）は無い。
  - `verify_narrow` は、census cells、census の索引、持ち越した各 context と行索引を、apply 後のパッケージから作り直したものと比べている。fresh open との厳密一致を本当に見ている。
  - 変異「`fresh &&` を外す（rewrite／strip で stage 済みの part にも views_only を付ける）」は、`verify_narrow`（workbook.rs:586）で 8 件落ちた。
- **delete の対応表**: `(0..n).filter(i != d)`。削除で `#REF!` に書き換わるシートは、`change.doc` またはテキスト経路の `docs.insert` で stage され、touched になる。
  `invalidate` の strip も `change.doc` を通る。どちらも select_tab より前に走るので、`fresh == false` になって views_only に入らない。
  part を共有する 2 シートの片方を消す場合は、消えたシートの part が新しい一覧に残る。`maps_sheets` は false を返し、census は丸ごと scan される。
  chart sheet、最後のシート（allow_empty）、3D の中と端、local name は PR のテストにある。
  名前と `localSheetId`、activeTab、first_visible は narrow でも読み直される（#575 と同じ）。
- **出力**: 2 つの経路は、パッケージに stage するものが同じ。narrow が変えるのは派生状態だけで、`to_bytes` は main と同じ。
  select_tab の corpus でも prefilter の on と off（off = main の経路）は一致した。違いが出たのは M1 の 3 入力だけ。
- **Err ⇒ byte-identical**: `a_refused_delete_changes_nothing` と corpus の `outcome` で確認した。M1 は、拒否が消える方向の変化である。
- **時計**: 差分に `Instant::now`／`SystemTime::now` は無い。`views_only_off` は非テストで `false`、`TAB_SKIPS` は `cfg(test)`。
- **手書き変異**: 2 つ（上記。1 つは kill、1 つは生存して m1 になった）。どちらもコミットしていない。

## Open questions 1・2（follow-up でよい）
- OQ1（select_tab の clone、100k 行で 118〜380 ms）: 「apply 後にその場で属性を書く」はポイズニング窓の中で tree を変えることになり、stage のモデルが崩れる。span レベルのバイト編集の方が筋がよい。
- OQ2（rebase が views_only の part を scan し直す、保存の 750〜850 ms）: こちらの方が効果が大きい。
  この PR で「属性だけを変えた part」という集合（`views_only`）が既にある。それを op の記録として rebase まで持ち越し、C6 の vouching 規則に
  「views_only として stage された part は census／index を持ち越せる」を足すのが最小の案。ただし、その後のセッション編集で part が再び stage されたら外す。
  ADR-0024 の note として follow-up にする。

## 他の open PR との干渉
#600（定義名の変更による無効化）と #601（remove_vba）は `sheet_ops` に触れる可能性があり、マージ時に `merge-tree` で確認する。生成物や公開名の衝突は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 2）
