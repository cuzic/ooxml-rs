# ADR-0041 レビュー（Opus, round 8）

対象: `docs/adr-0041-move-range` @ `2912e4d2`（PR #895, draft 8）。round 7 の指摘への対応として、行全体・列全体の参照の規則の書き直し、
§ 1.1 と L61 の `cm`/`vm`、§ 1.4 の `Lex` の行、spike c25–c28（`mvspike8.ps1`、`mvspike8.out`）が入った版である。
f8a9178d は spike のファイルだけで、ADR 本文の変更は 2912e4d2 にある。差分（`73a93045..2912e4d2`）、§ 1.1・§ 1.4・§ 2.1・§ 2.2・§ 2.6・
Test oracles、`spikes/adr-0041/` の生データを読んだ。

## 結論（先に）

converged: **yes**。行全体・列全体の参照は、F/X/U/E と同じ規則に従い、E の判定で除くのはシートの端にある短い辺だけになった。
これにより、round 7 M1 の `A:A → C:C` での `SUM(C:C)` は X、`SUM(C:D)` などは E になる。c25–c27 の 18 件はどれも、Excel と同じ文字列を書くか、拒否される。
名前付きケース c1–c28 のうち受理されるものも、すべて Excel の文字列と一致した。Blocker と Major はない。残りは nit 3 件である。

## 前ラウンドの解消状況

- M1（行全体・列全体の例外が spike の範囲を越えていた）: **解消**。§ 2.1 L131–137 は、長い辺を通常の edge line として扱い、
  E の判定から外すのは短い辺（列の参照なら 1 行目と 1048576 行目、行の参照なら A 列と XFD 列）だけにした。c25–c27 との照合は下の表のとおりである。
- m1（相対名を通して移動したセルを読む）: **解消**。c28 では、名前を `RefersToR1C1 = S!RC[-5]` で定義し、F1 と G2 から使う。
  `A1:B2 → C5` の後、名前の R1C1 は `S!RC[16379]` になった。これは列数 16384 を法として `RC[-5]` と同じなので、名前は変わっていない。
  もし名前がセルの移動に従っていたなら、F1 から C5 への `R[4]C[-3]` になっていたはずである。したがって、F1 は元の位置 A1 を読み続ける。
  R-n の「the name's text is Excel's, c28」の根拠になる（値を記録していない点は下の nit）。
- m2（`cm`/`vm`）: **解消**。§ 1.1 から `cm`/`vm` が外れ、L61 は「a `vm` cell or `cm` formula in `S ∪ D` refuses (§ 1.4)」になった。
  `cm` の数式はファイルでは `t="array" cm="1"` なので、§ 1.4 の「array formula's `ref`」の行で拒否される。§ 6 と ADR-0024 note（L1724）とも食い違いはない。
- nit（§ 2.6 の件数）: 解消。「U (1490) and the short-edge exception (181) … no F or X」になった。
- nit（`translate == false` の `Lex`）: 解消。§ 1.4 の行が「a rewritten formula (any `translate`) that the lexer cannot read」になった。
- nit（README の c21）: 解消。「resolves to its own cell, not a moved one」になった。

## 確認したこと（問題なし）

**c25–c27 と規則の照合**（S, D は列または行全体）:

| ケース | 参照 | Excel | 規則 | 判定 |
|---|---|---|---|---|
| c25 `A:A → C:C` | `SUM(C:C)` | `SUM(#REF!)` | X（`⊆ D`、`∩ S = ∅`） | 一致 |
| | `SUM(C:D)` / `SUM(B:C)` | 不変 / 不変 | E（C 列が D に入る） | 拒否 |
| | `SUM(A:C)` | `SUM(B:C)` | E | 拒否 |
| | `SUM(A:A)` | `SUM(C:C)` | F | 一致 |
| | `SUM(A:B)` | 不変 | E（A 列が S に入る） | 拒否 |
| | `=C5`、`SUM(C1:C3)` | `#REF!`、`SUM(#REF!)` | X | 一致 |
| c26 `A:B → B:C` | `SUM(C:C)` | `SUM(#REF!)` | X | 一致 |
| | `SUM(B:C)` | `SUM(C:C)` | E（`⊆ D` だが `∩ S ≠ ∅`、左の辺 B が S ∪ D に入る） | 拒否 |
| | `SUM(A:B)` / `SUM(B:B)` | `SUM(B:C)` / `SUM(C:C)` | F / F | 一致 |
| | `SUM(C:D)` / `SUM(A:C)` | `SUM(D:D)` / `SUM(B:C)` | E | 拒否 |
| c27 `1:1 → 3:3` | `SUM(3:3)` | `SUM(#REF!)` | X | 一致 |
| | `SUM(3:4)` / `SUM(2:3)` / `SUM(1:3)` | 不変 / 不変 / `SUM(2:3)` | E | 拒否 |

**既存の行全体・列全体のケースの再照合**（規則の変更の影響を受けるもの）:
- c11（`A:A → C:C`）: E1–E3 はどれも F で一致する。
- c11b（`A1:A1048576 → C1`）: E1 `SUM(A:A)` は F で一致する。E2 `SUM(A:B)` は、draft 7 では U だったが、draft 8 では E（A 列が S）になって拒否される。Excel は変えていないが、拒否なので安全側である。
- c15（`A1:XFD2 → A5`）: H3 `SUM(2:2)` は F で `SUM(6:6)` になり、一致する（H1/H2 は S の中なので読めていない）。
- c16 `Print_Titles` `$1:$2`（`A1:B2 → C5`）: 長い辺（1 行目、2 行目）は S ∪ D に入らない。短い辺 A 列（A1:A2 ⊆ S）は除くので U になり、一致する。
- c20（`A1:A1048576 → C1`）: H1 は F で一致する。H2 `SUM(2:2)` は U で一致する（短い辺 A 列は除く）。H3 `=A:A` は I で拒否される。
- c24（`A1:A3 → C1`）: H1/H3 `SUM(A:A)` と H2 `SUM(1:1)` は、どれも短い辺だけが当たるので U になり、一致する。
- その他の c1–c10、c12–c14、c16–c19、c21–c23 は行全体・列全体の参照を含まず、draft 8 では変わっていない（round 7 で照合済み）。
  受理されるものは、すべて Excel の文字列と一致する。

**規則が spike の外へ伸びる箇所**: 行全体の移動で列の参照を読む場合（例: `1:1 → 3:3` で `SUM(A:A)`）は、名前付きケースにない。
規則では、短い辺（A1）だけが S に入るので U になる。これは `fit3.py` の 181 件と同じ形（短い辺だけが S ∪ D に入る）で、Excel はどれも変えていない。
長い辺が S ∪ D に入る場合は、すべて E で拒否される。したがって、新しく受理する経路が Excel と違う文字列を書くことはないと判断した。

**他の PR**: ADR-0041 と `move_range` に触る open PR は、#895 だけである。

## Findings

### nit

- c28 は名前の R1C1 と数式の文字列だけを記録していて、F1 の値は記録していない。結論は名前の文字列から決まるので問題はない。
  ただし、spike をやり直すときは `F1.Value2`（移動後は空なので 0、従っていれば 1）も出すと、それだけで判定できる。
- § 1.4 L92 の「or the translator or meets `NameCollision`」は、語が抜けている（「or the translator meets」）。
  また、Why 列は upstream の `translate == true` の話だけなので、`translate == false` の `Lex` が拒否される理由（文字列を書き換えられない）を 1 句足すとよい。
- Test oracles 1 は、`ImplicitIntersection` で拒否される名前付きケースを挙げている。draft 8 で E に変わった c11b E2 と、c25–c27 の E の 10 件も、
  `PartialReference` で拒否されるケースとして同じように挙げると、実装者が c11b を draft 7 の U のまま書く取り違えを防げる。

## 判定

converged: **yes**（Blocker 0 / Major 0 / Minor 0 / nit 3）
