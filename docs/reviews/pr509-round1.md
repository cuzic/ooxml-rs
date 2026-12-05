# PR #509 レビュー（Opus, round 1）

対象: impl/0023-u4b1-range-writes @ 70a95b39df0415fe262dcdc5f7b8b8bbdc5e7aa5

## 結論（先に）
拒否の byte-identical、drop 前の検証、`DuplicateCellWrite`、clearing set（drop 後の対象で判定、部分グループは拒否、孤立した `f t="shared"` なし）、
`clear_range` の「内容のある格納セルだけ」、R1 の不変（`content_style_same` は引数の付け替えだけ）は、プローブでも正しく動いた。
ただし「読んで等しい」が Excel の実ファイルで成り立たない経路が 2 つあり、§6.2 の目的（変えていないセルは drop され、ガードにも当たらない）と
oracle 3（全部同じ値なら `Ok(0)`）が崩れる。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: 数式でないセルの数値を `v` の字面で比べるため、Excel が書いた array/spill のメンバーで値モード・数式モードの往復が `ArrayResultCell` で拒否される
- 根拠: 事前 drop は数式でないセルを R1 の `content_style_same` で比べ、`CellOp::Number` は `format_number` の字面と `v` の字面の一致を要求する。
  Excel は数式の結果を 17 有効桁で保存する（`=1/3` → `<v>0.33333333333333331</v>`、`format_number` は `0.3333333333333333`）。
  プローブ: `<c r='A1'><f t='array' ref='A1:A2'>1/{3;3}</f><v>0.33333333333333331</v></c>` と `<c r='A2'><v>0.33333333333333331</v></c>` の
  `A1:A2` を `read_range` して書き戻すと、値モード・数式モードとも `Err(ArrayResultCell { cell: "A2" })`（byte-identical は保たれる）。
  anchor（数式セル）はキャッシュを値で比べるので drop されるが、メンバーは数式を持たないので字面比較に落ちる。
  `{1;2}*1E-3` で `<v>2E-3</v>` のような指数表記でも同じ（`format_number(0.002)` は `0.002`）。spill のメンバー、内容を持つ merge メンバーも同じ経路。
  §6.2 は「unchanged merge members, table headers and array members are dropped before any guard sees them」を目的に掲げており、
  Excel が保存した動的配列・CSE 配列を含む領域の往復が通らない。テストの fixture（`rich()`、このクレートが書いた整数値）では表に出ない。
- 修正案: 事前 drop 側（R1 とは共有しない 0023 固有の規則として。キャッシュの比較と同じ扱い）で、`t` が無いか `n` の格納値を `parse_f64` の値で比べる。
  R1 の字面比較は変えない。`0.33333333333333331` と `2E-3` の array/spill メンバーを含む往復テストを足す（Issue の「数値の字面比較で oracle 3 が通らない」に当たるので、
  owner の確認が要るなら Open questions に書く）。

### M2（Major）: 正規形でない共有文字列の項目（`phoneticPr`/`rPh`、リッチ、重複項目）を持つセルは drop されず、何も変えていない往復で書き換わる
- 根拠: 文字列は `plan_string_write` の予測 index と、セルの `v` の index の一致で比べている（R1 の `CellOp::Shared` の腕）。
  `plan` は項目のバイトが正規形と完全一致するときだけ既存 index を返すので、日本語の Excel が普通に書く
  `<si><t>東京</t><phoneticPr fontId="1"/></si>` や、リッチ項目、同じ文字列の重複項目を指すセルは新しい index が予測され、一致しない。
  プローブ: `Workbook::new` で `東京`・`ab` を書き、sst を `<si><t>東京</t><phoneticPr fontId="1"/></si>` と
  `<si><r><rPr><b/></rPr><t>a</t></r><r><t>b</t></r></si>` に差し替えた本で `A1:B1` を値モードで往復 → `Ok(2)`。
  両セルが新しく追加された平文の項目（index 2・3）を指すようになり、ふりがな情報と書式が失われ、sst が増える。
  oracle 3 の「全部同じ値なら変化なしで `Ok(0)`」と §6.2 の目的に反する（日本語のブックでは文字列セルのほぼ全部が該当しうる）。
  Issue の仕様は「予約しない予測（`Content::Str { inline: false, text, runs なし }`）で比べる」で、PR は index 比較で代えている。
- 修正案: 事前 drop の `String` 書き込みは、読んだ状態の `Content::Str` と復号テキストで比べる（index は比べない）。
  ふりがなだけの差は等しい、リッチ（`runs` あり）は等しくない、を基本案として、リッチの扱いは owner に確認する（§6.2 は runs を比べると書いているが、
  `read_range` は平文しか返さないので、リッチのセルは値モードの往復で必ず平文に書き換わる）。phonetic 付きと重複項目の往復テストを足す。

### m1（Minor）: clearing set の検証条件（`ambiguous_group` なし、master が 1 つ、全メンバーが `ref` 内）にテストが無い
- 根拠: `covered_shared_groups` の 3 条件をまとめて消す変異でも `range_writes` の 37 テストが全部通った。
  全セルを覆うことが前提なので今の挙動に害は見つからなかったが、§6.3 の規則を守るテストが無い。
- 修正案: 2 つの master が同じ `si` を持つグループと、`ref` の外にメンバーがあるグループを全部覆う `clear_range` が
  `SharedFormulaMaster` で拒否され byte-identical であることを確かめるテストを足す。

### m2（Minor）: 実効数式と等しい `Formula` 書き込みは `validate_formula_text` を通らずに drop される
- 根拠: 数式テキストの検証（`InvalidFormula`、`MissingFunctionPrefix` など）は `plan_cell_writes` の中にあり、drop された書き込みには走らない。
  `_xlfn.` の無い `XLOOKUP(...)` を格納したファイルの数式モードの往復は `Ok(0)` になり、`write_cells` なら拒否される。
  読んで等しいので drop は妥当だが、「drop で検証を逃さない」の例外として post-acceptance note に書いておく。
- 修正案: ADR-0023 の U4b-1 note に 1 文足す（挙動は変えない）。

## 確認したこと（問題なし）
- 新しい文字列が 2 つ以上ある呼び出し: drop 前の予測 index は計画の `reserve` で付け直され、別々の項目になる。
- 全部 drop（`Ok(0)`）で strings registry の有効化を戻す。拒否は `forget_activation_on_error`。
- `IF(A1<2,"a&b","")`（`t="str"` キャッシュ）の値・数式モードの往復は `Ok(0)`、byte-identical。
- メンバー 2 つだけの `clear_range` は `SharedFormulaMaster`、グループ全体＋周辺は全部消えて孤立した `f` なし。
  master を数式、メンバーを定数と `RemoveFormula` にする `write_changed_cells` もグループ全体の置き換えになる。
- R1: `report_write` の比較は `(&w.op, w.style, ..)` を渡すだけで本体は同一。
- 他の open PR: #276（`strip_cells` の引数）と #491（`locate` の切り出し）は同じファイルに触るが、関数の重なりは無い。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）
