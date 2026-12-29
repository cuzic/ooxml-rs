# PR #783 レビュー（Opus, round 1）

対象: fix/xlsx-778-fullcalc @ c677aeba104cbad3cf309ec3405e8c9a929d9821

## 結論（先に）
`formula_changed_among` に入れた「内容マークの無いセルを飛ばす」は Commit の規則（`commit.rs` の calc inputs）と同じで、
飛ばしたことで立てるべき `fullCalcOnLoad` を落とすケースは見つからなかった（false negative なし）。#778 の最小入力は直る。
ただし、#778 と同じ oracle 1 の判定（`the Journal sets fullCalcOnLoad and the sequential side does not`）が、
生成器が出せる 2 手の入力でまだ落ちる。原因は「`formula_changed_among` だけが規則から外れていた」ではなく、
§6.2 の `base_formula = false`（コピー先の継承マーク）そのものにあり、Commit の生きたセルの判定も同じ誤りをする（M1）。
converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと
- **規則の一致**: `content_seq` の取り方（`tracked.content_seq` か、無ければ `carried.content_seq`）と、それがあるときの
  `base_formula`（carried 優先、無ければ `tracked.base_p.is_formula()`）は `calc_inputs_before` と同じ。
  tracked の `content_seq = None` は R2 が「P として Base（その epoch のスナップショット）と同じ」と判定したときだけ
  （`mod.rs` の R2、`truncate.rs` の巻き戻し）なので、内容マークの無いセルは formula-ness が基準と同じで、飛ばしても判定は変わらない。
- **`base_formula` を読む他の場所**: `commit.rs:461`（内容マークがあるときだけ使う）、`structural.rs:205`（読むのではなく carried への持ち越し）、
  `copy.rs:121`（書き込み）。判定に使うのは今回の関数と Commit だけで、PR 本文の主張のうち「`content_seq` を見ずに読むのはこの関数だけ」は正しい。
- **プローブ**（oracle 1 の固定ケースと同じ `Case`/`drive(..).finish_live()`、Fx::Oracle("A1:C5")、コピーは `SheetG { kind: 8, which: 127, name: 202 }`）。
  修正ありで通ったもの:
  スタイルのみ→コピー→行削除 / 列削除 / `delete_sheet`（Lenient・Strict）/ 名前変更後の削除 / コピーのコピー後の削除 /
  列挿入後の削除 / コピー後にコピー先へスタイル→削除 / コピー前に構造操作 / Base のスタイルのみのセルの削除 /
  Sheet1 をコピーして C1（数式・スタイルのみ）を行・列削除 / コピー先の数式に値を書いて削除・`RemoveFormula` して削除 /
  ソースに値を書いてコピー→削除 / Base の数式 C1 に値→epoch を閉じる→スタイル→行削除（seq・Journal とも true）。
  修正を外すと（main のコード）、固定テストを含む 11 件が同じ判定で落ちる。修正ありで残る失敗は下の M1 のものだけで、すべて内容マークがあり今回の修正の経路に入らない。
- **固定テスト**: 修正を外すと `full_calc_after_a_style_a_copy_and_a_column_delete_778` が `mod.rs:1201` で落ち、修正を入れると通る（PR 本文どおり）。
- **ADR-0031 の #778 note**: 中身は修正と一致。M1 を直すときは「Commit は正しい」という前提の書き方を直す必要がある。

## Findings

### M1（Major）: コピー先の数式セルに内容マークがあると、生きていても死んでも Journal だけが `fullCalcOnLoad` を立てる（#778 と同じ oracle 判定が 2 手で落ちる）
- 根拠: 次の 2 手が `mod.rs:1201` の `the Journal sets fullCalcOnLoad and the sequential side does not` で落ちる（修正あり。
  この経路は今回の修正に入らないので main でも同じ）。
  - `Content(Where::Sheet2(0,0), Lit::Formula("1+1"))`, `SheetOp(SheetG { kind: 8, which: 127, name: 202 })`
    （`"1+1"` は `lit_s` の候補、`Where::Sheet2` も生成器の候補。CI の oracle 1 がシード次第で引く）
  - 同じく `Lit::Formula("Sheet1!B1")` でも落ちる。その後にコピー先の列 A を削除しても落ちる（`dead_fx_changed` 経由）。
  - コピー前のスタイル→コピー→コピー先 A1 に数式を書く（削除なし／あり）も落ちる。
  Sheet2!A1 は Base で数式、ソース側は formula-ness が変わらないので Journal も立てない。コピー先 Cp!A1 は
  `copy_marks` が `Carry { content_seq: Some, base_formula: false }` を付けるので、Commit の生きたセルの判定
  （`commit.rs:477`）が「数式が増えた」と数え、Journal が `fullCalcOnLoad` を立てる。逐次側は数式→数式なので立てない。
  つまり誤りは `formula_changed_among` だけでなく、§6.2 が継承マークに `base_formula = false` を与えること自体にあり、
  PR 本文の「Commit 自身の規則が正しく、外れていたのはこの関数だけ」は成り立たない。#778 の種類の CI 失敗は残る。
  （向きは Journal が多く立てる側で、データの再計算漏れではない。）
- 修正案: `copy_marks` の `base_formula` を「コピー時点のソースセルの formula-ness（P として）」にする（コピー先の基準はコピー直後の状態。
  逐次側はそれとの差でしか立てない）。これで #778 の入力も直るので、今回の `continue` は残してもよいが ADR note の説明を合わせる。
  §6.2 の値を変えるので ADR-0031 の post-acceptance note に記録し、上の 2 手（`"1+1"` と、コピー先に数式を書く場合）を固定テストにする。
  修正後、コピー先で数式→値→数式のように formula-ness が戻る場合は Journal が立てず逐次側が立てる（oracle の許す向き）ことも確かめる。

### m1（Minor）: 新しい条件の carried 側（`.or(c.and_then(|c| c.content_seq))`）を外す変異が生き残る
- 根拠: 条件を `t.and_then(|t| t.content_seq).is_none()` にしても、`journal::tests::{structural, copy, sheets, splice, predicates}` と
  `oracle1::full_calc*` がすべて通る。落ちるべき入力は「Base の数式 A5 に値を書く→別の構造操作で epoch を閉じる（carried に内容マーク）→
  A5 にスタイル（tracked は内容マークなし）→ A5 の行を削除」で、変異では `dead_fx_changed` が false になる。
  oracle 1 は Journal が少なく立てる向きを許すので、この誤りを捕まえない。
- 修正案: `structural.rs` の `a_dead_cells_formula_change_is_kept` に上の手順を足し、`assert!(j.dead_fx_changed)` で固定する。

## 他の open PR との干渉
`journal/structural.rs`・`copy.rs`・`commit.rs`・ADR-0031 に触る open PR は本 PR のみ（#760 はテスト基盤で重ならない）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
