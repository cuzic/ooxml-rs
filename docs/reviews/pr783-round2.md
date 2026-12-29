# PR #783 レビュー（Opus, round 2）

対象: fix/xlsx-778-fullcalc @ 039306d77d0a6556e787aab122d7c4de4e516fd1

## 結論（先に）
round 1 の M1（Journal が多く立てる向き）と m1 は直った。ただし M1 の直し方、つまり継承マークの `base_formula` を
「コピー時点のコピー元セルの formula-ness」にしたことで、逆向きの誤りが入った。セッションがコピー元に書いた数式を
コピーが受け継ぎ、その後コピー元を数式でない値に戻すと、出力のコピー先にはキャッシュの無い新しい数式があるのに
Journal は `fullCalcOnLoad` を立てない（逐次は立てる）。main は同じ入力で立てていた。つまり退行で、再計算漏れになる（M1）。
oracle 1 は、formula を持つシートのコピーがあるケースで `cache/flag` 節を Base 自身が落ちるため waive しており、
この false negative を捕まえない（m1）。converged: no。

## 前ラウンドの解消状況
- M1（コピー先の数式セルに内容マークがあると Journal だけが立てる）: 解消。`a_formula_then_a_copy` と
  `a_style_a_copy_then_a_formula_on_the_copy` は main のコードでは `mod.rs:1201` で落ち、PR のコードでは通る。
  ただし直し方が新しい M1 を生んだ（下）。
- m1（carried 側の条件を外す変異が生き残る）: 解消。`.or(c.and_then(|c| c.content_seq))` を外すと
  `structural::a_dead_cells_formula_change_is_kept`（`structural.rs:267`）が落ちる。

## 確かめたこと
- **プローブ**（oracle 1 の `Case`/`drive(..).finish_live()`、Fx::Oracle("A1:C5")、`(逐次, Journal)` の `fullCalcOnLoad`）。
  PR のコードで `(true, true)` か `(false, false)`、つまり食い違いなしだったもの:
  コピー先の数式を数値に書き換える（コピーのコピー Cq で書き換えても同じ）/ コピー先で `RemoveFormula` してから行を削除 /
  数式をコピーした後にコピー元の数式を別の数式に変える（`(false, false)`。コピー時点の値を使ってもコピー先は変わらないので正しい）/
  コピー元に数値→コピー→コピー先に数式 / コピー元に数値→コピー→コピー元の入力を Base に戻す /
  コピー元に数式→コピー→コピー元の行削除・列挿入・名前変更・コピー先の `delete_sheet`。
  ただし Sheet1 のコピーは単独でも両側が立てる（`(true, true)`）。そのため Sheet1 をコピー元にしたプローブは、下の M1 を隠していた。
  M1 は Sheet2 をコピー元にして見つけた。
- **main の false negative**（PR 本文の主張）: 本当だった。main の `copy.rs`・`structural.rs` に PR のテストを載せて走らせると、
  `数式→コピー→コピー先に数値` は `(true, false)` になる（`a_number_over_the_copys_formula_still_flags` が `oracle1.rs:2759` で落ちる）。
  `数式→コピー→コピー先で RemoveFormula→行削除` も `(true, false)`。どちらもこの PR で直る（下の修正案でも直ったまま）。
  別の Issue にする必要はない。ただし m1 の oracle の穴は Issue にする。
- **コピー先で数式→数値→数式**（`a_round_trip_on_the_copy`、`(true, false)`）: ADR-0024 §7.1 R3 の Journal 側の規則は
  「保存時に 1 回、正味の内容変化で判定する」。最終状態の formula-ness が基準（コピー元の Base）と同じなので、
  Journal が立てないのは規則どおり。逐次側は 1 回ごとに判定してフラグが残る。oracle の許す向き（Journal ⊆ 逐次）で、
  Base のセルで同じ往復をした場合とも同じ。妥当。
- **`base_formula` の他の利用者**: 読むのは `commit.rs:461`（内容マークがあるときだけ）、`structural.rs:205`（carried への持ち越し）、
  `structural.rs:299`（`formula_changed_among`）だけ。書くのは `copy.rs:127` だけ。save の他の判定（calcChain の判定、style seed の判定）は
  `base_formula` を読まない。値の意味の変更が他に漏れる経路はない。
- **変異**: `copy_marks` の `base_formula` を `false` に戻すと（M1 の修正を外す）、`full_calc_after_a_copy` の 5 件中 4 件が落ちる
  （#778 の件は `formula_changed_among` の修正で通る）。PR 本文どおり。
- **他の open PR**: #760 が `copy.rs` に触るが、`copy_on` の 1 行（`sheet_mutant()`）だけで、この PR の hunk と重ならない。
  #777 は `oracle1.rs` の別の場所。

## Findings

### M1（Major）: コピー元に書いた数式をコピーが受け継ぎ、コピー元を数式でない値に戻すと、Journal が `fullCalcOnLoad` を立てない（再計算漏れ、main からの退行）
- 根拠: 次の 3 手で `(逐次, Journal) = (true, false)` になる（PR のコード）。main のコードでは `(true, true)`。
  - `Content(Where::Sheet2(0, 1), Lit::Formula("1+1"))`（Base で空の `Sheet2!B1`）、
    `SheetOp(SheetG { kind: 8, which: 127, name: 2 })`（Sheet2 を "Cp" として末尾にコピー。以降の `Where::Sheet2` はコピー元）、
    `Content(Where::Sheet2(0, 1), Lit::Number(3.0))`。3 手目を `ClearValue` や `RemoveFormula` にしても同じ。
  - Journal の出力: `Cp!B1` は `<c r="B1"><f>1+1</f></c>`（キャッシュなし）で、`<calcPr calcId="191029"/>`（フラグなし）。
    逐次の出力は同じセルで `fullCalcOnLoad="1"`。
  - 理由: `Cp!B1` の継承マークは `base_formula = true`（コピー時点のコピー元が数式）なので、Commit は Cp!B1 を「変化なし」と判定する。
    コピー元 `Sheet2!B1` は数式でなくなったので、Base（空）と formula-ness が同じで、これも変化なし。
    出力の数式セルの集合は Base（コピーは oracle の `with_copies` と同じく、セル書き込みなしのコピー＝Base のコピー元）と比べて
    `Cp!B1` が増えている。これは ADR-0024 §7.1 R3 の「the session's cell writes changed the set of formula cells」に当たるので、
    立てないのは R3 の規則違反。
  - PR の新しい note の「the sequential side judges a later write on the copy against the copy as the call made it」は、
    逐次側の 1 回ごとの判定の説明としては正しい。しかし Journal の判定は「正味（保存時に 1 回）」で、正味の基準はセッション前の状態にあたる
    「コピー元の Base」である。コピー時点の状態は、セッションの途中の状態である。
- 修正案: `copy_inputs` が記録する値を「コピー元セルの基準の formula-ness」にする。具体的には、carried があればその `base_formula`、
  無ければ tracked の `base_p.is_formula()` にする（`formula_changed_among` の `match (c, t)` と同じ式）。
  コピーのコピーでは、継承マークの `base_formula` がそのまま次へ渡る。こうすると、Journal が立てるときは
  「コピー元の書き込みかコピー先の書き込みのどれかが formula-ness を変えた」ことになり、逐次側も必ず立てているので、Journal ⊆ 逐次も保たれる。
  手元で `copy.rs` をこの式に変えて確かめた。上の 3 件は `(true, true)` になる。`full_calc_after_a_copy` の 5 件、
  `structural::a_dead_cells_formula_change_is_kept`、`journal::tests::{copy, sheets, structural, structural_calc}` もすべて通る（161 passed）。
  round 1 の M1 の入力も `(false, false)` のまま。
  あわせて、上の 3 手を `full_calc_after_a_copy` に `(true, true)` で固定する。ADR-0031 の #778 note と §6.2 の括弧書きを
  「コピー元セルの基準（carried の `base_formula`、無ければ tracked の `base_p`）の formula-ness」に直し、`copy.rs` の
  `CopyInputs::marks` のコメントも直す。

### m1（Minor）: oracle 1 は、数式を持つシートをコピーしたケースで `cache/flag` 節を丸ごと waive しており、Journal の `fullCalcOnLoad` の不足を捕まえない
- 根拠: `check_docs` は、Base 自身が落ちる節を waive する。`with_copies` の Base では、`live_base` が `cells_in(true)`（コピーを含む）、
  `formula_set()` が `cells_in(false)`（コピーを除く）なので、コピーに数式があると Base 対 Base で `set_changed = true` になる。
  その結果、`cache/flag` が落ちて waive される。上の M1 の入力で `check_docs(&b, &b, ..)` は `Ok(["cache/flag"])` を返す
  （コピーなしでは `Ok([])`）。残る検査は `mod.rs:1201` の一方向（Journal が立てるなら逐次も立てる）だけなので、
  Journal が立てない向きの誤りは、コピーのあるケースでは CI の oracle 1 に見えない。M1 が round 1 でも PR 本文の
  プローブでも見つからなかった理由はこれ。main の既存の穴（ADR-0031 C1 のハーネス）なので、この PR では固定テストで足り、
  oracle の修正は別 Issue でよい。
- 修正案: `Doc::formula_set` を `with_copies` の Base で `live_base` と同じ数え方にする（Base 対 Base で落ちないようにする）。
  これは Issue にして follow-up に回す。この PR では M1 の固定テストを `(逐次, Journal)` の両方で書く（今の
  `full_calc_after_a_copy` の書き方でよい）。

### n1（nit）: ADR note の「A number written over the copy's formula **still** sets the flag on both sides」
- main では Journal 側が立てていなかった（上の「main の false negative」）。「still」ではなく「now」にし、main の誤りだったことを一言書く。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）
