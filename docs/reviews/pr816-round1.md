# PR #816 レビュー（Opus, round 1）

対象: test/xlsx-792-flag-waiver @ de8cbd0a289cbda83298ccb47800e30b3a753586

## 結論（先に）
`cache/flag` の waive をなくす目的は達成している。`mod.rs` の「コピー先も書き込み済みに数える」はコピー時点の書き込みだけを受け継ぎ、
緩めすぎではない（下のプローブで確認）。ただし `formula_set()` の定義変更が `p_calc_chain` にも効き、コピーを含むケースで
calcChain 節を **緩めて** いる。コピーが calcChain を消さない変異が、oracle 1 の固定テストで捕まらなくなった（M1）。converged: no。

生成器の改善（Issue の受け入れ条件「生成テストが変異を見つける」）は、Open questions への回答どおりこの PR の範囲から外し、
#805 のマージ後の別 Issue とする。この PR の判定には含めない。

## Findings

### M1（Major）: `formula_set()` がコピーを数えるようになり、`p_calc_chain` がコピー後に残った calcChain を通すようになった
- 根拠: `formula_set()` を使うのは `p_cache`（`live_base` と `out.formula_set()`）と `p_calc_chain`（`predicates.rs:1211`）の 2 か所。
  `p_cache` の実際の比較は変わらない（`live_base` は前から `cells_in(true)`、出力 Doc には仮想シートが無い）。変わるのは Base 対 Base の
  waive の判定だけで、これは意図どおり。一方 `p_calc_chain` は、main では Base 側をコピー抜き・出力側をコピー込みで比べていたので、
  数式を持つシートのコピー後に calcChain が残ると `calcChain: kept although the formula-cell set changed` で落ちていた
  （Base 対 Base では両辺が同じ定義なので waive もされていなかった）。この PR では両辺ともコピー込みになり、等しくなるので通る。
  PR 本文の「calcChain の節は、コピーを含むケースでも比較される」は事実と逆で、この節はもともと比較されていて、今回緩んだ。
  - 変異: `sheet_ops/copy_sheet.rs` の `let chain_changed = shadow.census…` を `false && …` にする（コピーが calcChain を消さず、記録も立てない）。
  - この PR の oracle: `journal::tests::copy::` と `oracle1::full_calc_after_a_copy` は 44 件すべて通る（変異が生き残る）。
    コピー（`copy(1, "Cp", 2)`）だけのケースで、逐次の出力に calcChain が残ることをプローブで確認した。
  - `predicates.rs` と `mod.rs` を main に戻した oracle: `a_formula_then_a_copy`、`round_1_b1_the_copy_keeps_the_sources_recorded_strips`、
    `two_copies_take_their_own_guids_in_one_replay`、`table_renames_around_a_copy` など十数件が `[calcChain] … formula-cell set changed` で落ちる。
  - 製品側は `tests/copy_sheet.rs` の calcChain の確認が残るが、P は calcChain を比べない（ADR-0031 の note）ので、Journal の経路で calcChain が
    残る誤りは oracle 1 のこの節が頼り。
- 修正案: `p_calc_chain` は main の数え方（両辺ともコピー抜き、`cells_in(false)`）のままにする。たとえば main の `formula_set()` を残し、
  `p_cache` の `live_base` とその比較相手だけをコピー込みの別関数にする。両辺を同じ関数で数えれば、Base 対 Base では落ちず waive も起きない。
  上の変異（`chain_changed = false`）を固定テストで落とすこと（コピーした数式シートで calcChain が残った出力に `check_docs` が `Err` を返す、など）。

### m1（Minor）: oracle がコピーのケースで `cache/flag` を判定することを、製品の挙動と切り離して固定するテストが無い
- 根拠: 新テスト `a_base_with_copied_formulas_waives_no_clause` は Base 対 Base の waive が無いことしか見ない。#783 round 2 M1 の
  旧 Journal（`base_formula` をコピー時点のコピー元の formula-ness にし、`fx_changed` を立てない変異）を入れると、
  この PR の oracle では `a_formula_copied_then_taken_off_the_source` が oracle（`mod.rs:1203`、`Journal side: [cache/flag] … expected true`）で落ちる。
  同じ操作列を `finish()` に通すプローブも oracle で落ちた。main の oracle に戻すと、プローブは通り（waive）、同じテストは直接の
  `assert_eq!(flags, (true, true))` だけで落ちる。つまり今は oracle の効き目を、直接比較のテストが偶然一緒に見ている。
  将来この直接比較が書き換えられると、oracle が再び waive に戻っても気づけない。
- 修正案: 製品の挙動に依存しない固定テストを 1 本足す。例: `copy(1, "Cp", 2)` のあと逐次の出力のコピー側 `A1` から `<v>` を取り除き、
  `check_side_with(base_doc, edited, seq_rec, model)` が `Err("[cache/flag] …unwritten strip true…")` を返すこと。
  さらに、コピー元 `Sheet2!A1` への書き込みを **コピーの後に** 入れても同じく `Err` になること（`mod.rs` の受け継ぎがコピー時点だけであることの固定）。

## 確かめたこと
- **`mod.rs` の受け継ぎは緩めすぎでない**: `content_written` を読むのは逐次側の `stripped_unwritten`（`predicates.rs:1367`）だけで、
  Journal 側の判定（`deps_all` と `content_changed`）には効かない。受け継ぐのはコピーが成功した時点で `content_written` にあるコピー元のセルだけ。
  書き込まれたセルは数式なら `<v>` を持たず、コピーの時点でキャッシュを取り戻す経路も無いので、受け継いだセルが「strip に見える」のは書き込みのせいだけ。
  プローブ（コピー先 `A1` の `<v>` を手で消し、逐次の記録で `check_side_with`）の結果、どれも `[cache/flag] … unwritten strip true` で `Err`:
  書き込みなし／コピー後にコピー元 `A1` へ数式／コピーのコピー（その間にコピー元へ書く）／コピー後の rename。コピー後の書き込みはコピー先を免除しない。
  main の oracle では、同じケースは Base 対 Base で waive されて通る（この PR で新しく捕まるようになった）。
  コピー後の行挿入は試していないが、受け継ぎは id で持つ（`moved` と同じ）ので、位置がずれても対応は崩れない。コピー元が消えたセルは `pos_of` で落ちる。
- **ほかの oracle への影響**: `formula_set()` の利用は `predicates.rs` の 2 か所と新テストだけ。`with_copies` の Base を使うのは
  `Pair::base_doc`（oracle 1）と `history/across.rs`（Journal 側の記録）だけで、ほかの oracle（7/12/13/14、truncate、bisim）は `Doc::of` の Base
  （仮想シートなし）を使うので `formula_set()` の値は変わらない。`history/across` は `cache/flag` を比較するようになるが、
  `journal::tests::history` は手元で全件通った（M1 の calcChain の緩みは `across` にも同じくかかる）。
- **固定テストで比較が効くこと**: 上の m1 のとおり、R2 変異は oracle 自身で落ちる（この PR）。main の oracle では waive されて落ちない。
- **テスト時間**: 追加はコピー 1 回あたり `content_written` の 1 走査と、`formula_set()` の範囲の拡張（コピー分のセル）だけで、ケース数は同じ。
  PR 本文の差（生成テスト 2 本で 249 s → 257 s）は負荷の違いの範囲と見てよい。悪化の指摘はなし。
- **他の open PR**: #815 が `journal/tests/mod.rs` に触るが、冒頭の `use` 付近だけで、この PR の hunk（`Pair::step` のコピー処理）と重ならない。

## 手元で回したもの
- `cargo test -p ooxml-xlsx --all-features --lib -- journal::tests::history journal::tests::copy:: journal::tests::oracle1::full_calc_after_a_copy`（82 passed）
- 上の変異 2 種（R2、`chain_changed = false`）を、この PR の oracle と main の oracle でそれぞれ。プローブと変異はコミットしていない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
