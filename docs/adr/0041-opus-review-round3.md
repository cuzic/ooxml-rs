# ADR-0041 レビュー（Opus, round 3）

対象: `docs/adr-0041-move-range` @ `b855e892`（PR #895, draft 3）

## 結論（先に）

converged: **no**。round 2 の 6 件は、M2 の一部を除いて解消した。動かした数式の規則（moved-formula rule）は、
u20 でも単純な例でも正しく働く。ただし、draft 3 で新しく入った § 2.1.1 の分類に Major が 3 件ある。
1 件目として、CF/DV の数式を Position に入れたため、DV のリストの参照元のような値の参照が古いまま通る。
2 件目として、「読めなければ拒否」の基準に ADR-0003 の精密な先行セルを使っている。このため `SUBTOTAL`、`XLOOKUP`、
`INDIRECT` がブックに 1 つでもあれば、すべての move が拒否される。これは表の「`INDIRECT` は見ない」と矛盾する。
3 件目として、値を参照する登録簿の行のうち約 10 行がどの分類にも入っておらず、既定の分類も書かれていない。
Q2 は答えられる状態にある。Q1 の (C) は、この 3 件を直すまでは、拒否の多さも古いまま残る参照も owner が比べられない。

## 前ラウンドの解消状況

- M1（動かした数式自身の参照）: 解消。§ 2.1.1 に「Moved formulas」の規則が入った。下の確認を参照。
- M2（登録簿の行ごとの分類）: **一部だけ解消**。3 つの分類（Scan / Position / Refuse if unreadable）と、
  組み込みの名前、D \ S の扱いは決まった。分類の一覧は例を並べたもので、登録簿の全行は覆っていない（下の M3）。
  CF/DV の扱いは新しい問題になった（下の M1）。読めない場所の基準も新しい問題になった（下の M2）。
- m1（§5.6 の行、Q3 の理由）: 解消（§ 2.2 で §5.6 の行を加え、identity の論点も足した）。
- m2（N7、R2 の範囲）: 解消（§ 3 Class。`barrier_targets` は `journal/mod.rs` L1334 で合っている）。
- m3（h3 の意味）: 解消（キャッシュの `<v>` と `t`。`cm`/`vm` は残す）。
- nit（`ExternalReference`）: 解消（`Referenced`）。

### moved-formula rule の確認

- `translate=False`、`B1: =A1`、`A1:B1` を右へ 2 列: R1 = `A1` が S に入り、R1 ≠ R0 + offset なので拒否。正しい。
- `translate=True`、同じ例: R1 = `C1` = R0 + offset なので受理。D1 は `=C1` になる。正しい。
- `translate=True`、`B1: =$A$1`: R1 = `$A$1` が S に入り、ずれていないので拒否。正しい。
- `translate=False`、`A1: =B1` を右へ 1 列: R1 = `B1` が D に入り、R0 は S の外なので拒否する。受理すれば循環参照になるので正しい。
- 重なり（`A1:A2` を下へ 1 行、`A2: =A1`）: `translate=False` は拒否し、`translate=True` は `A3: =A2` で受理する。正しい。
- u20 の 2 回目（`G4:H10`、+1 行 +1 列、translate=True）: G10/H10 は `=B11+C11`、`=D11*2` になる。
  R1 は S ∪ D（G4:I11）の外なので受理する。upstream の `Translator` の結果と同じになる。
- 「(B) は (C) が拒否する move だけを変える」は、動かした数式については成り立つ。
  ただし Position に入れた値の参照（下の M1）では成り立たない。

## Findings

### M1（Major）: CF/DV の数式を Position に入れたので、値の参照が黙って古くなる。しかも (C) の表に書かれていない

- 根拠: § 2.1.1 の Position は「CF/DV `sqref` **and their formulas** (they are evaluated at their own positions,
  which do not move)」である。理由として挙げているのは sqref（評価する位置）の話で、数式が**読む**セルの話ではない。
  例えば DV のリスト `formula1 = $A$1:$A$10`（登録簿 L19）や CF のしきい値 `=$Z$1`（L17）、x14 の `xm:f`（L20）がある。
  これらは cell formula と同じく値の参照である。`A1:A10` を動かすと、ドロップダウンは空のセルを指したまま受理される。
  Excel の cut ならこの参照は追従する。
  - (C) の「References left stale」の欄は「none among the scanned places; `INDIRECT`/`OFFSET` …」としか書いていない。
    owner には、DV のリストの参照元が古くなることが見えない。
  - 推奨の理由「keeps decision 4's promise」も、この種類の参照については成り立たない。
  - 「(B) can be added later and changes only moves (C) refuses」も成り立たない。(B) なら DV のリストを書き換えるので、
    (C) が受理した move の結果が変わる。
- 修正案: 次のどちらかにする。
  (i) CF/DV の数式（L17/L19/L20）を Scan に入れる。対象は、行も列も `$` で固定した参照と、名前を経由した参照に限る。
  相対参照は位置に属するとして Position に残す。こうすると、round 2 で心配した自己参照の CF（`A1>0`）は拒否されず、
  リストの参照元としきい値は拒否される。
  (ii) Position のままにし、(C) の表の「References left stale」と「Later change」の欄に CF/DV の数式を書く。
  推奨の文言もそれに合わせる。

### M2（Major）: 「読めなければ拒否」が ADR-0003 の精密な先行セルを基準にしているので、`SUBTOTAL` が 1 つあるだけで move がすべて拒否される

- 根拠: § 2.1.1 には「a cell formula whose precedents ADR-0003 §2.3 (a) cannot make exact refuses the move」とある。
  表の「Work beyond (A)」にも「an intersection test … (from the ADR-0003 precedents, `formula::precedents`)」とある。
  ADR-0003 §2 は allowlist 方式で、表に無い関数はすべて `Everything` になる。
  `formula/functions.rs` L193 の除外には `OFFSET`、`INDIRECT`、`LOOKUP`、`SUBTOTAL`、`AGGREGATE`、`GETPIVOTDATA`、`DSUM` などが並ぶ。
  ADR-0003 L314 によると、`XLOOKUP` などの `_xlfn.` 関数も除外される。ほかに `ca="1"`、UDF、データテーブル（§2.3 d）、相対名（§2.3 f）も `Everything` になる。
  先行セルが `Everything` の数式は、どの S ∪ D とも交わる。したがってブックのどこかにこれらの数式が 1 つあれば、
  そのブックではどの move も `Referenced` で拒否される。
  - これは表の「`INDIRECT`/`OFFSET` text is not seen」と矛盾する（実際には「見えないので常に拒否」になる）。
  - 「Expected refusals」は「a move of data that a formula … elsewhere reads」としか書いていない。owner は拒否の多さを過小に見積もる。
  - 基準もずれている。(C) が守ると約束しているのは「Excel の cut なら書き換える参照を古く残さない」ことである。
    Excel の cut が書き換えるのは、数式の文字列に書かれた参照トークンだけである。一方、ADR-0003 の先行セルは
    再計算のための「何を読みうるか」を表す。(B) の書き換えも、`structural.rs` と同じく参照トークンに対して行うはずである。
- 修正案: Scan の交差判定は、lexer が出す参照トークンと名前に対して行う。3-D 参照と行・列全体の参照を含め、
  ADR-0018 の structural rewrite が見るのと同じ単位にする。「読めなければ拒否」は、lex できない場合と未知の `ext` だけにする。
  `INDIRECT`/`OFFSET` の文字列の中身は、表のとおり既知の制限として書く。

### M3（Major）: 値を参照する登録簿の行が、どの分類にも入っていない。既定の分類も無い

- 根拠: § 2.1.1 は「the implementation PR fills the column for every row」と書く。ADR-0018 §2.2 の ADR ↔ data テストは、
  ADR の文章と `locations.rs` のデータを照らし合わせるものである。ADR に分類が書かれていない行は、実装者が決めることになる
  （AGENTS.md の「仕様に無い判断は実装で決めない」に反する）。
  Scan と Position のどちらの一覧にも無い行のうち、値を参照するものは次のとおり。
  - L27 シナリオの `inputCells/@r`
  - L28 統合の `dataRef/@ref`
  - L29 `webPublishItem/@sourceRef`
  - L37 テーブル列の `calculatedColumnFormula`/`totalsRowFormula`。テーブルの外を指せる。§ 2.1 の「Reference」の定義には入っているが、Scan の一覧には無い。
  - L42 VML の `x:FmlaLink`/`x:FmlaRange`（旧式のフォームコントロール）
  - L46 図形の `@textlink`
  - L55 接続の `parameter/@cell`
  - L56 ctrlProps の `@fmlaLink`。「control `linkedCell`/`listFillRange`」が L30 だけを指すのか、L42/L56 も含むのかが読めない。
  - L64 `x15:rangePr/@sourceName`
  - L70 webExtensions の `xm:f`
  
  バイナリの L59（ActiveX の `LinkedCell`）と L57/L58 は、「Refuse if unreadable」の 3 つの例のどれにも当たらない。
  これらを Position にすれば、M1 と同じく黙って古い参照が残る。
- 修正案: 既定の規則を 1 文で書く。「Position に挙げた行以外で参照を持つ行は Scan。中身を読めない行（L57–L59 など、
  ADR-0018 で `XX` の行）は、その part が動かすシートにかかっていれば拒否」。
  そのうえで、Position の一覧を登録簿の行番号で書く。これで ADR ↔ data テストが ADR の文章から決まる。

### m1（Minor）: (C) の表の u20 の欄が事実と違う

- 「the first move's only formulas outside `S` are G4:H9」とあるが、G10/H10 も S の外にあり、D（F3:H9）にも入らない。
  この 2 つは走査され、A10:C10 を指すので受理される。結論（passes）は変わらないので、文を直すだけでよい。

### nit

- § 1.1 の「except `@r`, the formula text (1.3) and a formula's cached value (stripped, 1.5)」では `t` が落ちるかどうかが読めない。
  § 2.2 (A) の「the cached `<v>` and `t`」と同じ語にそろえる。
- Scan の「user defined names (not `_xlnm.*`)」について。`_xlnm.Criteria`/`_xlnm.Extract`/`_xlnm.Consolidate_Area` は値の参照に近いので、
  Position の一覧で組み込みの名前を名指しするほうが安全である。

## Q1・Q2 について（決定はしない）

- Q1: 3 案の並べ方と、(C) を推す理由（fail-closed、Excel の spike が要らない、upstream と受理範囲が重なる）は妥当である。
  ただし、M1 と M2 を直すまでは、(C) の「古いまま残る参照」と「拒否の多さ」の欄が実際と合っていない。
  (C) の作業量も、M3 で既定の分類を書くまでは確定しない。M1–M3 は文章の修正で済む（いずれも 1〜3 文）。
  直した後なら、owner が Q1 に答えられる状態になる。(A) は今のままでも選べる。
- Q2: 答えられる状態にある。(A)/(B) の分け方、§5.6 の新しい行、Q3 の identity の理由との整合はどれも妥当である。

## 判定

converged: **no**（Blocker 0 / Major 3 / Minor 1 / nit 2）
