# ADR-0041 レビュー（Opus, round 7）

対象: `docs/adr-0041-move-range` @ `3888111a`（PR #895, draft 7）。round 6 の指摘への対応として、規則 I（暗黙の共通部分）、
行全体・列全体の参照の規則、`vm` の拒否、L30/L48 の変更、spike c18–c24（`mvspike5`–`7`）、
ランダム spike（`gen3.py`、`fit3.py`、`out3.txt`）が入った版である。§ 1.1・§ 1.4・§ 2・§ 5・§ 6・Test oracles、
`spikes/adr-0041/` の生データ、ADR-0024 の post-acceptance note を読んだ。

## 結論（先に）

converged: **no**。規則 I は c1 E4・c18・c19・c22 の全ケースと合い、受理する経路はどれも Excel の文字列と一致する。
`python3 gen3.py && python3 fit3.py` を手元で再実行し、`cases3.txt` が同一であることと、件数（disjoint 1689、U 1490、E 181 がすべて不変）を確かめた。
ただし、行全体・列全体の参照を「S の中なら F、それ以外はすべて U、E にしない」とした規則は、spike が試していない場合にも及んでいる。
`R ⊆ D` の X と、長い辺が D に入る場合である。どちらも、普通の範囲では Excel が `#REF!` を書くか、上書きした辺を削る（X 133/133、c4 H7）。
ADR はこれらを U として受理し、移動してきたデータを読む参照を黙って残す（M1、Major）。残りは Minor 2 件と nit である。

## 前ラウンドの解消状況

- M1（c1 E4 の裸の範囲）: **解消**。規則 I が、関数の引数でない複数セルの参照を拒否する。c1 E4、c18 の E1/E2/E5–E8、c19 K1、
  c20 H3（`=A:A`）、c22 の E1–E3/E7/E8 は、どれも拒否される。Excel が書き換えた c18 E2（`=A1:A2` → `=C5:C6`）と c20 H3 も含まれるが、
  拒否なので安全側である。受理されるのは、検証済みの引数（c18 E4 `INDEX`、c22 E4/E5/E6/E9/E10）と単一セル（c18 E3）である。
  さらに `t="array"`/`cm` の数式（c18 G1/J1 は `Formula2` の動的配列。ファイルでは `t="array" cm="1"`）も受理され、いずれも Excel の F と一致する。
- m1（行全体・列全体）: 規則と spike は入った。spike が試した範囲（`fit3.py` の 3,360 件、c11、c11b、c15 H3、c16 `Print_Titles`、c20、c24）では、
  どれも Excel と一致する。ただし、規則の書き方が spike の範囲を越えている（下の M1）。
- m2（相対名を通して移動するセルを読む）: **未解消**（下の m1）。CF の部分（アンカー以外のセルが読むセル）は、c9c で解消した。
- m3（`vm`）: § 1.4 の拒否行、§ 5 の `RichValue`、§ 6 と ADR-0024 note（L1724–1725）で解消した。ただし § 1.1 と L61 に古い文が残っている（下の m2）。
- m4: 解消。L48 は X になった。L30 は、アンカーを P、`@linkedCell`/`@listFillRange` を X に分けた。
- nit 3 件: 解消。L5 は「P（shared `ref` by § 2.4）」になった。他のシートの `S!#REF!` は c23 で固定された。
  R-n は「either axis of either endpoint」と書かれた。

## 確認したこと（問題なし）

- **規則 I の実装可能性**: `formula/parse.rs` は `Expr::Func { name, args }` を持つ。そのため、「検証済みの引数の位置に `Expr::Ref` が単独で入っている」かどうかは、
  木の上で一意に決まる。括弧（c18 E5）、演算子（E6、c22 E7）、共通部分・和集合（`Intersect`/`Union`）、`Range` 式は、
  どれも単独の引数ではないので拒否される。入れ子（`IF(x,SUM(A1:B1))`）は、SUM の引数として受理される。これは関数の引数の型で決まる Excel の評価と矛盾しない。
  名前を使うセル（`=nmA`）では、セルの中に参照がなく、名前の側が参照の文脈として F になる（c8 nmA）。これも Excel と同じである。
- **名前付きケースの照合**: c1–c24 の出力を、F/X/U/E/I と行全体の規則に当てはめた。受理されるものはすべて Excel の文字列と一致した。
  c16 `Print_Titles`（`$1:$2`）は、draft 6 では E で拒否されていた。draft 7 では U で受理され、Excel も変えていない。c10 J1（リストの入力規則の元の範囲）は、I の対象外で F になり、Excel と一致する。
- **`fit3.py`**: E に分類された 181 件は、どれも短い辺（列の参照なら 1 行目の数セル）が S ∪ D に入るものである。長い辺が 64 セルを超えると、
  `covered` は常に偽を返す。また、ランダムな S は 3 × 3 以下なので、F と X は 0 件である。
- **§ 1.4 / § 5 / ADR-0024 note**: `RichValue` と `ImplicitIntersection` は、§ 1.4 の表と § 5 の一覧の両方にある。
  note の「`cm`/`vm` (h3) do not arise」も § 6 と一致する。Test oracles には、c1–c24、3,360 件の表、I と行全体の例外の変異が入った。

## Findings

### M1（Major）: 行全体・列全体の参照の例外が、spike の範囲を越えて X と「D に入る長い辺」まで U にしている

- 根拠: § 2.1 には「A whole-row or whole-column reference … is F when it lies in `S` (c11, c15, c20) and otherwise U, never E」とある。
  - `gen3.py` の S は 3 × 3 以下なので、行全体・列全体の参照が `⊆ D` になることも、長い辺（1,048,576 セルの列や 16,384 セルの行）が S ∪ D に入ることもない。
    `fit3.py` を再実行すると、F 0 件、X 0 件で、E の 181 件はすべて短い辺によるものである。
  - S が列全体の名前付きケースは、c11（`A:A → C:C`）、c11b と c20（`A1:A1048576 → C1`）である。どのケースにも、D の中の列を読む参照（`SUM(C:C)`、`SUM(C:D)`）はない。
    長い辺が S に入るケースは c11b の `SUM(A:B)` だけで、Excel はこれを変えていない（U と一致する）。
  - このため、例えば `A:A → C:C` の移動で、ほかのセルにある `=SUM(C:C)` は、規則どおりなら X（`#REF!`）になるが、例外によって U になる。
    普通の範囲では、Excel は D の中の参照に `#REF!` を書く（X 133/133、c4 H2 `SUM(#REF!)`）。また、上書きされた辺を削る（c4 H7 `SUM(F6:G6)` → `SUM(G6:G6)`）。
    ADR はテキストを変えずに受理するので、`SUM(C:C)` は移動してきた A 列のデータを黙って合計する。列ごとの移動はよくある操作で、
    列全体の合計もよくある書き方なので、`Ok` のまま Excel と違う結果になる経路が開いている。
  - § 2 の冒頭は「every rule this op accepts matches Excel on every spike case it covers」と書くが、この例外は、spike が覆っていない場合を規則で受理している。
- 修正案: 例外を、spike が覆った形だけに絞る。行全体・列全体の参照 R は、`R ⊆ S` なら F、`R ⊆ D` かつ `R ∩ S = ∅` なら X とする。
  長い辺が D に入る場合は E（拒否）にする。それ以外（短い辺だけが S ∪ D に入る場合と、c11b のように長い辺が S に入る場合）は U とする。
  あるいは、spike に 1 ケース足して（`A:A → C:C` で `SUM(C:C)`、`SUM(C:D)`、`SUM(B:C)`）、結果に合わせて書く。

### m1（Minor）: 「相対参照を含む名前を通して移動したセルを読むセルは、元の位置を読み続ける」という R-n の新しい文に、根拠がない

- 根拠: c21（`mvspike5`）は、F1 を選択して `nmUp = S!A1` を定義し、F1 と G2 に `=nmUp` を置いている。移動後の `RefersToR1C1` は `S!RC` である。
  c14 の `nmLeft` も同じく `RC` で、c8 の `nmRel`（A1 を選択して `S!B2` → `R[1]C[1]`）の読み方とも合う。このことから、`Names.Add` の A1 形式は
  選択したセルではなく A1 を基準に解釈されたと考えられる。そうであれば、`nmUp` は「そのセル自身」を指す名前であり、F1 は F1 を、G2 は G2 を読む。
  どちらも S（A1:B2）を読んでいない（もし選択したセルを基準に解釈されていたなら、移動で `RC[-5]` が `RC` に変わったことになり、R-n と矛盾する）。
  どちらの解釈でも、c21 は新しい文の根拠にならない。ADR もこの文には spike の番号を付けていない。
- 修正案: 名前を `RefersToR1C1` で定義する（例えば `=S!RC[-5]` を F1 から使い、A1 を読ませる）。その後で `A1:B2 → C5` を実行し、
  名前の R1C1 と、F1 の値が元の位置を読むかどうかを記録する。結果が違えば、round 4 M1 の拒否に戻す。

### m2（Minor）: § 1.1 と L61 は、まだ「`cm`/`vm` は要素と一緒に移動する」と書いている

- 根拠: § 1.1（L59）の「Cell styles, inline strings, rich text, `cm`/`vm`, … travel with the element」と、
  § 2.2 の L61「`cm`/`vm` travel with the element」が残っている。一方、§ 1.4（L85）は `vm` のセルを拒否し、§ 6 と note は「do not arise」と書く。
  挙動は § 1.4 で決まるが、文書が食い違っている。
- 修正案: § 1.1 から `cm`/`vm` を外して「(`vm` refuses, 1.4)」とする。L61 は「`vm` refuses (1.4); `cm` only on arrays, refused」にする。

### nit

- § 2.6 の「F, U and the whole-row/column rule match Excel on all 3,360」について。`fit3.py` では F と X は 0 件なので、「U (1,490 + 1,689 disjoint) and the 181 short-edge E」と書く方が正確である。
- 規則 I は `parse.rs` の木を使う。§ 1.4 の `Lex` は `translate == true` の場合しか書いていない。`translate == false` で parse できない数式が参照の文脈にあるとき、
  拒否する（`Lex` か `UnrewritableReference`）ことを 1 句足すとよい。
- README の c21 の説明「relative name」は、m1 の結果に合わせて直す。

## 判定

converged: **no**（Blocker 0 / Major 1 / Minor 2 / nit 3）
