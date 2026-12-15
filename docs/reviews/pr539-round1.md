# PR #539 レビュー（Opus, round 1）

対象: fix/xlsx-537-fullcalc @ 2c97f0704ee60cebf33ab4e09bfbaad3f5c5be92

## 結論（先に）
ADR の読みは正しく、修正は oracle 1 の `Doc` を P に揃えるもので、述語は厳しくなる方向にしか動かない。
R3 が `t="d"` を種にしない変異は固定ケース 2 件で落ちるが、生成された oracle 1 では 2,000 ケースでも落ちない（m1、テストの穴）。
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## ADR の読み
- §4.4: "The **content-changed** cells are those with a carried content mark or whose content (not only
  `s`) differs from their snapshot now, **content as P sees it**: value with its type and rich runs, ..."
- §7.1 R3: "**Seeds**: the **content-changed** cells (§4.4: content compared as P compares it, ...)" と
  "`fullCalcOnLoad` is set when the strip set has a cell, ..."
- P（`project.rs` の `cells_and_rows`）は、モデル化しない保存型（`t="d"`、未知の `t`、解析できない数値）を
  `raw_value = (t, v)` として cell のモデル文字列に入れる（`value` は `Empty`）。製品側の
  `state::p_content` も同じく `PContent::Raw(t, v)` を返し、`mod.rs` の `content_seq` は `*p == t.base_p` で決まる。
  よって「P は `t="d"` の raw `t`/`v` を比べる。R3 はそれを種にする」という PR の読みは ADR と製品の両方に合う。

## 厳しくなる方向かの確認
`content_differs`/`content_differs_in` の呼び出し元をすべて見た（`p_cache` の `cache/own`・`changed`、
`p_dimension` の `differing`、`DimensionCarries::observe`、`dimension_barrier_cells`、by_id/oracle_strength のテスト）。
変更は「差がある」を増やすだけ。`changed` が増えると Journal の `stripped_unwritten`
（`deps_all` のうち `changed` に無いもの）から引かれる集合も増えるが、`t="d"` のセルは定数で
誰の dependent にもならないので、従来捕まえていたものを見逃す経路は無い。`p_dimension` では raw だけが違うセルが
`differing` に入り、そのシートで carries の検査の代わりに上限検査が走るようになるが、上限はもともと
`rec.changed` を含み、そのセルは実際に違うので正しい。

## 変異（手書き、コミットしない）
- **A: R3 が `t="d"` を種にしない**（`p_content` で `"d" => PContent::Empty`）: 固定ケース 2 件が落ちる。
  `oracle1_with_structural_ops`・`oracle1_with_chart_sheets`・`oracle1_with_structural_chart_sheets` は既定数で通り、
  `OOXML_J2B_CASES=2000 OOXML_J0_CASES=2000` でも `oracle1_with_structural_ops`・`sequential_equals_shadow`（両方）が通る。→ m1。
- **B: 種にしてはいけないときに種にする**（`t="d"` を一度見たら、R2 の復元で `content_seq` を消さない）:
  生成の `oracle1_with_chart_sheets` が既定数で `[cache/flag] fullCalcOnLoad: true in the output, expected false` で落ちる。
  なお「P が等しく raw が違う `t="d"`」は作れない（R2 が raw で先に判定する）ので、P 比較そのものを狙う変異は等価になる。

## 他の raw の形
`project.rs` は `t="e"`（`Val::Error`）、`t="b"`（`0/1/true/false` は `Val::Bool`、それ以外は raw）、
`t="str"`（`Val::Str`）、`inlineStr`（`str_val`、rich runs を保持）、`t="s"`（sst を解決、runs を保持）を `value` で持ち、
製品の `p_content` と同じ区分なので、同じ盲点には当たらない。解析できない数値・`b`・`s` の添字と未知の `t` は今回の `raw` で拾われる。
残る差は n1 のみ。

## Findings
### m1（Minor）: 生成された oracle 1 は「`t="d"` を種にしない」変異を落とさない
- 根拠: 変異 A。2,000 ケースでも生成テストは緑で、落とすのは今回の固定ケースだけ。`WVal::Iso` は `Groups` の
  `wval_all_s` に 1/10 の重みでしか出ず、さらにその書き込みだけが `fullCalcOnLoad` を決める状況（他の書き込みが
  既にフラグを立てていない）が要る。#537 が一度しか出なかったのも同じ理由。挙動は正しく、固定ケースが守っている。
- 修正案: follow-up でよい。raw だけの書き込み（Iso、および未知の `t`）を依存のあるセルへ 1 つだけ行うケース族を
  生成器に足すか、`Position` の `Everything` の入力セルに対する Iso 書き込みの重みを上げる。

### n1（nit）: `BaseCell` は formula の `cm` を持たない
- 根拠: 製品の `PContent::Formula` は `cm` を含むが、`BaseCell.formula_shape` は kind と `FormulaAttrs` だけ
  （`cm` は P のモデル文字列の `cm` ブロックにはある）。今の生成器で `cm` だけが変わる書き込みは見つけられなかった
  （`set_dynamic_formula` は kind も変える）ので、現状は到達しないと思われる。同じ族の将来の穴として記録だけする。

## 実行（release、手元）
- 既定数: `full_calc_after_revert_and_group_write`（2）、`oracle1_with_structural_ops`、`oracle12_*`（4）: 7 passed。
- CI: Rust ジョブ（test, clippy, codegen --check）はレビュー時点で pending。他のジョブはすべて pass。マージ前に Rust ジョブの緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
