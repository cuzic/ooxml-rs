# ADR-0024 post-acceptance note「Three ops for ADR-0039 M2」レビュー（Opus, round 1）

対象: `docs/adr-0024-m2-ops` @ `739fa156`（PR #844）。note の記述は note ではなくコードと照合した
（`crates/ooxml-xlsx/src/journal/`、`edit.rs`、`dynamic.rs`、`layout.rs`、`registry/styles.rs`、`snapshot.rs`、`canonical.rs`、`graph.rs`）。

## 結論（先に）

(a) 行と列のスタイル（D）は成り立つ。sequential の `set_row`/`set_columns` は何も strip しないので、R3 に seed が無いことは sequential と一致する。
「既存セルは塗り直さない」も、shadow が同じ `missing_cell_style` を使い、P が missing cell をモデルから外すので矛盾しない。
(b) 名前付きスタイルの追加（N）は、session の `cellStyleXfs` 項目が参照する font/fill/border/numFmt を C4（R4）が根として数えない。
そのため、使っていない名前付きスタイルは保存で黙って消え、使っているものは参照がずれる（B1）。Base に `cellStyleXfs` が無い場合も決まっていない（M3）。
(c) 静的配列（A-write）について。anchor からの相対範囲は replay・truncation・C6 の後でも成り立つ（問 1 は「corner id は要らない」で正しい）。
Content key を anchor だけに付けるのも正しい（問 2）。ただし「範囲の全セルが target で changed set に入る」は §4.4 とコードに合わない（M1）。
R3 の seed が anchor 1 セルなので、結果セルを読む式の cache を sequential より少なく strip し、oracle 1 もそれを見逃す（M2）。
**converged: no**（Blocker 1 / Major 3）。

## Findings

### B1（Blocker）: session の `cellStyleXfs` 項目が参照する font/fill/border/numFmt を C4 が残さず、番号の付け替えもしない。使っていない名前付きスタイルは Base node への復帰で消える

- 根拠:
  - `compact_styles_inner`（`registry/styles.rs` L2440 以降）が生き残る session 項目を集める経路は 1 つだけ。
    sheet の `col/@style`、`row/@s`、`c/@s` から session の `cellXfs` をたどり、その `xf` の font/fill/border/numFmt を集める（L2455–2500、L2548–2566）。
    `cellStyleXfs` は走査されない。§7.1 R4 の規範文も「part A では `c/@s` か `c/@v` だけが session 項目を参照できる」と書いている。
  - Base node への復帰（L2618–2637 の `reset_part`）を止める条件は `no_session_dxf` だけで、`cellStyleXfs` と `cellStyles` の件数は見ていない。
    note は「dxfs と同じく、追加は Base node への復帰を止める」と書くが、コードにその仕組みは無く、note もそれを変更として挙げていない。
  - `BaseStyleCounts`（L252–272）には `cellStyleXfs` の件数が無い。session の `cellStyleXfs` 項目を見分ける手段がない。
  - 再現（机上）: (1) `add_named_style("Hi", font = 新しい太字)` の後、どのセルにも使わずに保存する。
    `order`、`font_order` などはすべて空で、`no_session_dxf` は真なので、`styles.xml` は Base node に戻り、名前付きスタイルが出力から消える。
    sequential 側は残す（upstream openpyxl でも `wb.add_named_style(ns)` → `save` は残る）。データを黙って失う。
    (2) session font を 2 つ作り、cell が参照する順を追加した順と逆にする。C4 は font を正準順に付け替えて `cellXfs` の `fontId` を書き直すが、
    `cellStyleXfs` の `fontId` は古い番号のままになり、別の font を指す。(3) 名前付きスタイルを適用し、その後セルを別の `xf` に変える。
    `cellXfs` からの参照が無くなった session font は落とされ、`cellStyleXfs/@fontId` はぶら下がる。
- 修正案: note に次を書く。(i) `BaseStyleCounts` に `cell_style_xfs`（と `cell_styles`）を加える。
  (ii) C4 は Base の件数より後ろにある session `cellStyleXfs` 項目をすべて根として扱う。sheet の参照より前に表の順で走査し、
  その font/fill/border/numFmt を正準順の先頭に置き、同じ対応表で `cellStyleXfs` の id を書き直す。これらの項目自身は compaction しない。
  (iii) `cellStyleXfs` か `cellStyles` の件数が Base より多ければ Base node に戻さない。(iv) §7.1 R4 の規範文を直す。
  (v) oracle 1 の固定ケースとして「追加して使わずに保存」「session font 2 つを逆順で使う」「適用後に外す」の 3 つを加え、
  それぞれ「根として扱わない」と「veto しない」の変異で落ちることを確かめる。

### M1（Major）: 「anchor と範囲の全セルが target で、どれも changed set に入る」は §4.4 ともコードとも合わない。実装者が dimension と fast path を決めることになる

- 根拠:
  - target は plan の report から作られる（`journal/mod.rs` L973–977。§4.4 でも target は「plan が target にするセル」）。
    静的配列の plan は anchor 1 セルの `CellOp::ArrayFormula` だけで（`dynamic.rs` L204–207）、結果セルには書き込まない。
    範囲のセルを target にするには、plan の外で target を作る必要がある。note はその作り方を書いていない。
  - 仮に target にしても、結果セルの node は変わらない。そのため R2 の `write_back` は `cur == t.state` の枝（`journal/mod.rs` L1646）に入り、
    `differs = false` にする（その場で「restore」する）。「changed set に入る」は成り立たない。
    `CellState` は node だけから作られる（`journal/state.rs` L389–394、L452 以降）。census 上の役割（結果セルであること）は anchor の `FCell` から導かれる
    （`census.rs` L188–194 の `result_anchor`）ので、結果セルの snapshot が持つものは何も無い。
  - 影響 1: sequential は `dimension` を `array.last` まで広げる（`worksheet.rs` L436–449）。Journal は changed set だけで広げる
    （`journal/commit.rs` L936–943、`canonical.rs` L418 以降）ので、範囲の終わりまで届かない。oracle 1 の `dimension` 述語はこの差を許すので、テストでは見つからない。
  - 影響 2: `truncate_fast` を使えるかは、書き込み前の report で判定する（`journal/mod.rs` L1028–1032 の `!group_or_array`）。
    target が anchor だけなら、配列の op は fast path の対象になる。target が範囲全体なら、§10.3 の「target が 2 つ以上の call」に当たって replay になる。
    note の記述とコードのどちらに従うかで、§10.3 の挙動が変わる。
- 修正案: target は plan の report のまま anchor だけとし（§4.4 は変えない）、「範囲の全セル」の文を削る。
  次の 2 点を明記する。(i) C5（と J1d の `dimension` 読み取り）は、changed set にある配列 anchor について、census の `result_range()` の終わりまで広げる。
  (ii) 静的配列の op を fast path の対象にするかどうか。対象外にするなら `Fast.eligible = false` とする。
  対象にするなら、anchor の restore で census が戻ることを oracle 14 の固定ケースで示す。

### M2（Major）: R3 の seed が anchor 1 セルで、sequential は範囲全体を seed にする。結果セルを読む式の cache が残り、oracle 1 はそれを見逃す

- 根拠: sequential の `plan_writes` は、静的配列について `Rect{anchor..range.last}` の dependents を strip する（`edit.rs` L1191–1197）。
  Journal の R3 は content seed ごとに `Rect::cell` だけを使う（`edit.rs` L1626）。graph の walk は、見つかった dependent の結果範囲は広げるが、
  seed 自身の結果範囲は広げない（`graph.rs` L329–364、`dependents_of_seeds_in` の `fids` 経路だけが `result_range` を足す。`edit.rs` L716–724）。
  note の「anchor が content-changed seed で、strip test が結果セルを扱う」は anchor が strip set に入る場合の話で、結果セルを読む dependent は扱っていない。
- 再現（机上）: Base に `A1 = X1+1`（cache あり）、`A2 = 5`、`C1 = A2*2`（`<v>10</v>`）がある。`set_array_formula(A1, "X1:X2+1", A1:A2)` を実行する。
  sequential は `C1` を strip し、`fullCalcOnLoad` を立てる。Journal は `A1` だけを seed にするので、`C1` の `<v>10</v>` が残る。
  A1 はもともと式なので formula-cell 集合は変わらず、`fullCalcOnLoad` は立たず、calcChain も残る。
  oracle 1 の cache 述語では、`A2` は P 上の content（値 5）が変わらないので通り、両側の `fullCalcOnLoad` 述語もそれぞれ成り立つ。
  `Ok` のまま cache が古くなり、検証では見つからない。
- 修正案: `calc_strip_deps` で、census 上の配列 anchor である content seed には、その `result_range()` の矩形も seed に加える
  （現在の census を使うので、構造操作の後でも範囲が合う）。oracle 1 の cache 述語では「content が変わった anchor の結果セル」を「content が違う」と数える。
  上の固定ケースを加え、seed を `Rect::cell` に戻す変異で落ちることを確かめる。
  動的配列（sequential は anchor から MAX までを seed にする）にも同じ差が既にある。この PR の範囲外として Issue にする。

### M3（Major）: Base に `cellStyleXfs` が無いとき、追加した項目が index 0 になり、既存のすべての `xf` の親スタイルになる

- 根拠: registry は Base に `cellStyleXfs` が無いことを受け入れる（`registry/styles.rs` L4278 の `t9_base_without_cell_style_xfs_keeps_its_default`）。
  `cellStyleXfs` が 1 件でもあれば、既定スタイルはその先頭になる（L1374–1377）。`Format` の書き込みも `xfId="0"` を付ける（L1690、L1852）。
  そのような Base で `add_named_style` が 1 件目を追加すると、`xfId` が 0 か省略の既存 `cellXfs` はすべてそのスタイルを親に持つことになる。
  Excel は `apply*` の無い項目を親から解決するので、ファイル中のセルの見た目が変わる。shadow と sequential は同じことをするので oracle 1 は通る。
  note の拒否条件にこの場合は無い。
- 修正案: 次のどちらかに決めて note に書く。(a) 先に `cellXfs[0]` から作った Normal 項目を index 0 に置き、`cellStyle name="Normal" xfId="0" builtinId="0"` が無ければ加える
  （upstream openpyxl は常に Normal を 0 番に書く）。(b) `NotExpressible` で拒否し、Err ⇒ byte-identical のテストを付ける。
  `cellStyles` が無く `cellStyleXfs` がある場合の扱いも書く。

### m1（Minor）: `BaseStyleCounts` に `cellStyleXfs` の件数が無く、内容による適用は `xfId` を検査しない

- 根拠: note は「`StyleXf` は `BaseStyleCounts` の中に Base の `cellStyleXfs` 件数を持つので、件数の違う capture は font と同じく拒否される」と書く。
  しかしその欄は無く（L252–272）、`content()` は `xfId` を `attrs` の中の文字列としてそのまま書く（L300–303、L2054 以降。`base_ref` を通るのは font/fill/border だけ）。
- 修正案: 既にあるかのような書き方をやめ、変更として書く。欄を加え、`content()` で `xfId < cellStyleXfs の件数` を検査する。

### m2（Minor）: N の拒否条件と仕様に抜けがある

- 根拠: 表が満杯のとき `StyleTableFull { table: "cellXfs+cellStyleXfs" }` になる（`registry/styles.rs` L1536–1539、`registry/mod.rs` L36）が、note の拒否条件に無い。
  upstream の `NamedStyle.hidden` を受けるか、known difference にするかも決まっていない。
- 修正案: 拒否条件に上限を加える。`hidden` は受けるか、ADR-0039 §10 に書く。

### m3（Minor）: 静的配列の事前検査は sequential のメソッドにあり、`plan_writes` には無い

- 根拠: `implicit_references` による `MissingReference`、範囲の終わりの範囲検査、anchor の検査は `set_array_formula_with_result` の中にある（`dynamic.rs` L190–203）。
  `plan_call` から `plan_with_headers_clearing` に渡すだけでは、これらの拒否が抜けるか、エラーの種類が変わる（oracle 1 (i)）。
- 修正案: これらの検査を `plan_dynamic_formula` と同じように 1 つの関数にまとめ、sequential と Journal の両方がそれを呼ぶことを note に書く。

### m4（Minor）: 付随して直す箇所

- 根拠: §7.1 R4 の「part A の op は `row/@s`、`col/@style` を設定しない」は、(a) が入ると成り立たない。
  `BarrierCall::AddNamedStyle` を `workbook_scoped()`（`journal/op.rs` L335）に入れないと、`accept_inner` が sheet index を検査し（`journal/mod.rs` L738–745）、
  sheet を取らない呼び出しを誤って拒否する。
- 修正案: R4 の文を直し、`workbook_scoped` に加えることを note に書く。

### n1（nit）: R1 の理由づけ

- 根拠: `group_or_array` は書き込む前の状態で判定するので、普通のセルに作る anchor は (b) に当たらない。
  R1 が skip しない本当の理由は、`content_style_same` が `ArrayFormula` に対して false を返すこと（`edit.rs` L569）。
- 修正案: 理由をそう書き直す。

### n2（nit）: replay での `NoSuchStyle`

- 根拠: truncation は末尾を切るので、add を切れば、それより後の利用もすべて切れる。
  note の書く「replay で `NoSuchStyle`」は起こらない。仮に起これば §3.2 により `JournalInternal` になる。
- 修正案: 「起こらない」と書く。

## 問いへの回答

1. anchor からの相対範囲: 正しい。op は生まれた epoch の座標で、同じ prefix の上で replay される。truncation は末尾を切るだけで、C6 の後は commit mark より前を replay しない。
   どの場合も anchor の位置と範囲は記録したときと同じになる。結果セルの C2 snapshot は不要（M1）。
2. Content key を anchor だけに付けること: 正しい。結果セルへの後の書き込みは `ArrayResultCell` で拒否されるので、key が衝突しない。
   ただし target は anchor だけにする（M1）。
3. session の `cellStyleXfs` index: F12 は守られる（公開されない）。C6 は出力から再び有効化するので問題ない。
   問題は compaction で、B1 と m1 に書いた。
4. D の R3 と既定スタイル: sequential の `set_row`/`set_columns` は strip しないので、seed が無いことは一致する。
   「既存セルは塗り直さない」も、shadow と sequential が同じ `missing_cell_style` を使い、P が missing cell を外すので、oracle 1 の比較と矛盾しない。
5. note が決めていないこと: M1（dimension、fast path）、M3、m1–m4。

## 判定

converged: no（Blocker 1 / Major 3 / Minor 4 / nit 2）
