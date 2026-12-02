# PR #206 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1b @ f73fdaa9278c34a9485f898f963b613ad3d6e232

## 結論（先に）
round 1 の M1、M2、m1〜m3、n1 は挙動で解消を確かめた。m4 は J1g に回す（受け入れ済み）。
作者がレビューの依頼外で入れた 2 つの変更は、どちらも**テストコードだけ**の変更だった
（`journal/project.rs` は `#[cfg(test)]`。製品コードの差分は round 1 で見た `commit.rs` のガードだけ）。
(a)「内容の比較に `f` の種類と属性（`ca` など）を含める」は、P と製品側の `state::p_content` の比べ方と同じで、
ADR の R3「content as P compares it」を忠実に読んだものである。
(b)「style-sensitive なブックで、既定でない style を持つ作られたセルを style の変更と数える」は、
生の `s != 0` で判定しているため、R3 のどちらの読み方にも合わない。R3 どおりの Journal 出力を拒否する入力がある（M1）。
**converged: no**。

## 前ラウンドの解消状況
- M1（Journal の flag 判定が「狙った全セル」）: 解消。flag は正味で内容が変わったセルで判定するようになった。
  `fixed_57`（両方の順序）が通り、round 1 の再現手順で両側とも C1 を strip して flag を立てる。
- M2（#199 との merge）: 解消。`--remerge-diff` で確かめた。手で解いたのは regression ファイル 2 つ、`tests/mod.rs`、
  `predicates.rs`、`saved.rs`、ADR で、製品コードには及んでいない。regression 行は両側の和集合になっている
  （origin/main の行と round 1 head の行で欠けたものは 0。oracle1 は 10 行、poi は 24 行。`23e32ebc…` と `ca7af95f…` も残っている）。
  dxfs は unreferenced の対象から外れた。`fixed_59` でバリア op が両側を通る。
- m1: `fixed_58` を足した（作者は、style seed を見ないガードの変異で落ちることを手で確かめたと報告）。
- m2: `dimension` の期待値を、op リストの targets とバイトから計算するようになった。changed set は「差分を含む」ことだけを assert する。
- m3: 免除は条項ごとになった（`clause`/`WAIVED`）。`dependents` の `Err` は `cache/graph` で失敗になる。
- m4: J1g に回した（ADR note に記載。受け入れ済み）。
- n1: 解消。PR タイトル、ADR、`saved.rs` から古い文言が消えている。

## 実行
- journal の lib テスト: 178 ok / 5 ignored（このうち 1 つは、コミットしないレビュー用のプローブ）。
- `OOXML_J0_CASES=1000` で oracle1 の generator 2 つが ok（201 s）。proptest の regression 行は両側のものがすべて残っていて、新しい行は増えていない（`git status` が空）。

## 依頼外の 2 つの変更の検証
差分: `git diff origin/main...HEAD -- crates/ooxml-xlsx/src ':!*tests*'` は `commit.rs`（round 1 のガード）と
`project.rs`（`BaseCell.style` / `formula_shape`）だけ。`project.rs` は `journal/mod.rs` の `#[cfg(test)] mod project;` の下にある。
2 つの規則を実装しているのは `tests/predicates.rs` の `Doc::content_differs` である。

### (a) `formula_shape`（`f` の種類と `ca`/`aca`/`bx`/その他の属性）を内容に含める: 忠実。指摘なし
- P（`project.rs`）の model には `FormulaAttrs { ca, aca, bx, other }` と `FormulaKind` が入っている。shared の
  group 属性は `Plain` に正規化される。製品の seed 判定 `state::p_content` も `ca`/`aca` を持つ。
  したがってこの変更は、R3 の「content-changed は P が比べるように比べる（group 属性は無視）」をテストが製品と同じに読むよう直したものであって、規則の変更ではない。
- プローブ（Base は `C1 = <f ca="1">A1*2</f>` に `<v>`、`D1 = C1+1` に `<v>`）では、次の 3 つとも両側で D1 を strip して flag を立て、P は一致した。
  - `set_formula(C1, "A1*2")`
  - `set_formula(C1,"A1*3")` のあと `"A1*2"` に戻す
  - `set_number(C1,5)` のあと `set_formula(C1,"A1*2")`

  sequential は呼び出しごとに依存先を strip するので、`ca` が変わって seed になり依存先を strip しても、Journal の strip は sequential の strip の部分集合のままである。

### (b) 作られたセルの `s != 0` を style の変更と数える: R3 に合わない（M1）

## Findings

### M1（Major）: oracle の「作られたセルの style 変更」が生の `s != 0` で判定しており、R3 どおりの Journal 出力を拒否する
- 根拠: `predicates.rs` の `content_differs` の `(Some(x), None) | (None, Some(x))` 腕は
  `style && raw(c).s.unwrap_or(0) != 0` である。行・列の既定 style も、どの op がセルを作ったかも見ていない。
  一方、製品の規則（ADR の C3b note (d)）は「append 時に sensitive だった style 書き込みで、セルがまだ差分を持つもの」である。
  R3 の本文は「style-only changed cells when style-sensitive」で、こちらは §4.4 の changed set に従う。プローブの結果は次のとおり。
  Base は style-sensitive（`B1 = CELL("color",A2)`、`C1 = B1+1`、どちらも `<v>` あり）。行 2 は `s="1" customFormat="1"` で、A2 は存在しない。
  - **b2**: `StyleIndex(0)` を A2 にかける。style 書き込みが A2 を作り、解決後の style は行の既定 1 から 0 に変わる。
    C3b (d) でも R3 本文でも style seed になる。Journal は B1 と C1 を strip して flag を立て、sequential も同じ結果になる。
    ところが `Pair::finish` は `Journal side: [cache/flag] fullCalcOnLoad: true in the output, expected false` で panic する
    （`s` が無いので 0 と読まれ、changed に入らない）。R3 どおりの出力を拒否しており、round 1 の M1 と同じ種類の誤りである。
  - **b1**: `set_number(A2,5)` のあと `ClearValue(A2)`。#182 の規則で A2 は `s="1"`（行の既定）付きで作られ、そのあと空になる。
    解決後の style は変わっておらず、style 書き込みも無い。製品は seed にせず B1 を残す（C3b (d) どおり）。
    oracle は `Journal side: [cache/deps] Sheet1!B1 keeps a <v> but Sheet1!A2 changed in content` で panic する。
    oracle に合わせると、Journal が C3b (d) に無い seed を足す「修正」を招く。
    R3 本文を §4.4 の changed set どおりに読めば、A2 は存在が違うので style-only の変更とも読める。
    ADR が 2 通りに読める点であり、oracle が片方を黙って選んでいる。
  - b3（`StyleIndex(1)`、行の既定と同じ）と b4（`set_number` だけ）は、どちらの側も同じ結果で通る。

  generator はこれらの形（style-sensitive、style 付きの行や列、存在しないセル、style 0 や値を書いてから消す）をまだ作らないので、テストは通る。
- 修正案: 作られたセルの style 側の判定を、製品の規則（C3b (d)）と同じ根拠にする。つまり、
  style-sensitive な Base で、その side の op 記録上 style 呼び出しが targets にしたセルのうち、Base と差分が残るものを style-changed とする
  （sequential 側の呼び出しごとの規則は今のままでよい）。生の `s` は見ない。
  b1、b2、b3 を fixed case にし、b2 では両側が strip して flag を立てることを assert する。
  b1 で seed を足すかどうか（R3 本文の「style-only changed」と C3b (d) のどちらを正とするか）は Open questions に書き、
  ADR の J1b note に oracle の規則として (a) と (b) の両方を書く（今は ADR note のどちらにも記載が無い）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
