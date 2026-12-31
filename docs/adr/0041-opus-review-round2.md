# ADR-0041 レビュー（Opus, round 2）

対象: `docs/adr-0041-move-range` @ `1e7f1d1b`（PR #895, draft 2）

## 結論（先に）

converged: **no**。round 1 の 11 件はすべて解消した。ただし新しい推奨案 (C) に Major が 2 件ある。
1 件目として、(C) の走査は S の外の参照しか見ない。このため、動かした数式自身が S を指す参照は古いまま通る。
`translate=False` の相対参照と、`translate=True` の絶対参照がこれにあたる。
推奨の根拠である「References left stale: never」と「(B) は後から足すだけ」は、どちらも成り立たない。
2 件目として、走査の対象を登録簿の行ごとに決めていない。ADR-0018 §2.2 は操作ごとに 1 行 1 規則を求めているが、
どの行が「参照」に数えられるか、読めない場所で fail-closed にするかが書かれていない。
このため (C) の実装量と、拒否の多さを owner が比べられない。
Q2 の選択肢と推奨、barrier op として扱う分類、calc・行・sst の規則は、細部の文言を除けば妥当である。

## 前ラウンドの解消状況

- M1（Q3 P6 行との矛盾）: 解消。Q2 として owner の問いになり、§ 3 Hints は Q3 の行を正しく引いている。
- M2（upstream のハイパーリンク）: 解消。Context 3 を訂正し、§ 4 に known-difference の行を加えた。
- M3（(B) が未定義）: 解消。(B) は推奨から外れ、§ 2.1 の表に「行ごとの規則が書けるまで見積もれない」と明記された。
  owner が (B) を選んだら、この部分をもう 1 ラウンド見る。
- M4（fail-closed 案が無い）: 解消。(C) が加わり、比較表もできた。(C) の中身は下の M1 と M2 を参照。
- m1（拒否の列挙）: 解消。§ 1.4 の最後の段落に共通の拒否を書き、`Lex`/`NameCollision` を加えた。
  下端・右端と非原子性は § 4 の known-difference に入った。
- m2（ピボットなど）: 解消（§ 1.2）。
- m3（1.1 と 1.5、sst、dimension、空の行）: 解消。Q2 の h3 との食い違いが新たに残る（下の m3）。
- m4（分類・changed set・echo）: 解消。新しい文言に N7 との食い違いがある（下の m2）。
- m5（独立した oracle）: 解消（Test oracle 1 の格子モデルと `Translator` 照合）。
- m6（P6 の範囲）: 解消（§ 3 Scope、§ 4 と Delivery 4）。
- n1: 解消（`TranslatorError` を名指しした）。

## Findings

### M1（Major）: (C) の走査が、動かした数式自身の参照を見ていない。「never stale」と「(B) は後から足すだけ」が崩れる

- 根拠: § 2.1 の定義は「any reference in a formula place … **outside `S`**」で、§ 1.4 も「a reference outside the block」と書いている。
  一方、S の中の数式は § 1.3 でしか扱われていない（`translate` によってテキストを保つか、オフセットだけずらす）。
  これで次の 2 つが受理され、参照が古くなる。
  - `translate=False`: `A1=5`、`B1==A1` で `move_range("A1:B1", cols=2)` とする。D1 は `=A1` のままで、A1 は空になる。
    Excel の cut なら `=C1` になる。
  - `translate=True`: `B1==$A$1` を A1 と一緒に動かすと、`$A$1` は動かず空のセルを指す。
  どちらも (C) の表の「References left stale: never」に反する。推奨の第一の理由である
  「no reference is silently left pointing at a moved or overwritten cell」にも反する。
  さらに、後から (B) を足せば、これらの受理済みの結果が変わる（M3 round 1 の「translate との順序」の問題がここに残る）。
  したがって「(B) can be added later: it only changes moves (C) refuses」も成り立たない。
- u20 との関係: 2 回目の move（`G4:H10`、translate=True）の数式は G10/H10 の `=A10+B10` と `=C10*2` で、
  参照先は S ∪ D（G4:I11）の外にある。1 回目の S（D4:F10）は定数だけである。したがって、下の修正を入れても u20 は通る。
- 修正案: (C) の走査に、動かした数式の参照も加える。そのうえで
  「`translate=True` で、移動前に S の中に収まっていた相対参照だけは受理する（中身と一緒に動く）」と例外を書く。
  この例外を入れないなら、表の「never」と「purely additive」を「S の外からの参照について」に弱める。
  Test oracle 2 と 4 に、上の 2 例を拒否のケース（または known 制限）として加える。

### M2（Major）: (C) の「参照」を登録簿の行ごとに決めていないので、実装量と拒否の多さが見積もれない

- 根拠: ADR-0018 §2.2 は「Every row has, per operation, exactly one of the rules … a missing rule fails the ADR ↔ data test」と定めている。
  move は新しい操作なので、(C) でも `LOCATIONS`（`crates/ooxml-xlsx/src/locations.rs`）と `EXTENSIONS` に move の列が要る。
  § 2.1 の表は「ADR-0018's validate step already enumerates them」と書くが、既存の dispatch は
  シート名の prefix を手がかりに rewriter を呼ぶ仕組みで、矩形との交差は判定しない。
  ADR-0003 の依存グラフ（`edit.rs` L721 `dependents_of_seeds`、`graph.rs` L329）を使えるのはセルの数式と名前までである。
  CF・DV・x14・スパークライン・グラフ `c:f`・`cx:f`・ピボットのソース・コントロールの `linkedCell`（L30）などは、
  構文ごとの交差判定を新しく書く必要がある。
  次の点が決まっていない。
  - **どの構文を「参照」に数えるか。** Formula/Location の行は数えると読める。一方、Sqref/Range/Cell の行
    （CF/DV の `sqref`、L26 `cellWatch`、L54、ハイパーリンクの `location`、選択範囲）は § 1.2 で「位置に残る」とされているだけで、
    拒否の対象かどうかが書かれていない。
  - **組み込みの名前。** `_xlnm.Print_Area`、`_xlnm.Print_Titles`、`_xlnm._FilterDatabase` は defined name なので、
    書かれた定義のままだと走査の対象になる。印刷範囲を設定したブックでは、範囲の中の move がほぼすべて拒否される。
    相対参照で自分自身を指す CF（`sqref` がデータ範囲全体で、式が `A1>0`）も、§ 2.1 の「union」の規則で同じく拒否される。
    これらを数えるかどうかで、(C) の使い勝手は大きく変わる。
  - **読めない場所。** 未知の `ext` URI、lex できない式、3-D 参照、依存グラフが精密な先行セルを持たない式
    （ADR-0003 §2.3 a）について、fail-closed で拒否するのかが書かれていない。(C) は fail-closed であることが存在理由なので、
    ADR-0018 §2.2 の completeness scan と同じ扱いを明記する必要がある。
    `INDIRECT` の文字列は Excel の cut でも追従しないので、既知の制限として書けば足りる。
  - **D \ S に残る数式。** 上書きされて消える数式（u20 の 1 回目の move では G4:H9）も「outside S」に入る。
    この数式が S ∪ D を指していれば、消える数式のために拒否することになる。u20 は、G4:H9 の数式が A–C 列しか指さないので通る。
    表の u20 の欄の「nothing references the moved blocks」は、この理由を正しく表していない。
- 修正案: (C) について「move の列」を表にする。各行を「交差すれば拒否」「対象外（位置に残る）」
  「未知・読めないなら拒否」のどれかに分類し、組み込み名と range-applied の相対参照の扱いを決める。
  そのうえで、表の「Work beyond (A)」の欄を数え直す。上書きされる D \ S のセルは走査から外す。
  (A) と比べたときの拒否率は、コーパス走査（既存スクリプトでよい）か、少なくとも見込みを Q1 に書く。

### m1（Minor）: §5.6 にはシート内の cut の行が無い。Q2 (A) は Q3 の「identity」の理由と向き合っていない

- ADR-0024 §5.6 の行は「copy rows or cells, within or across sheets」と「cut/paste **across** sheets = copy + clear」の 2 つで、
  シート内の move は定義されていない。§ 2.2 の「§5.6 defines a cut as copy + clear」と § 3 Ids の引用は言い過ぎである。
  Delivery 1 の ADR-0024 note に、§5.6 の新しい行（シート内の move）を加える。
- Q3 (A) の決定理由は「hidden data follows identity; a copy creates a new identity」である。§ 3 では、動いた中身は
  D の id の新しいエントリになる。Q2 (A) の推奨理由には「move は複製しない（S は空になる）ので InteropGrabBag の漏れにあたらない」
  という論点を足すべきである。これがあれば owner は Q3 の理由と矛盾しないことを確かめられる。選択肢そのものは妥当である。

### m2（Minor）: § 3 の barrier の説明が ADR-0024 と食い違う

- 「keyed ops on other cells move past it as across any barrier」は、ADR-0024 A.2 の N7（「a keyed entry never moves past a barrier op on its sheet」）と逆である。
  本文に並べ替えは無く、Commit は seq 順に適用する。この一文は削る。
- 「R2 keeps its byte-identical restore within the epoch」が成り立つのはセルの target だけである。§ 1.2 で書き換わる
  `<hyperlinks>`、comments part、VML はセルではないので R2 では戻らない。move して戻したときにこれらもバイト同一にしたいなら、
  § 1.2 で `ref` や VML の `x:Row`/`x:Column` をその場で書き換える（要素を消して末尾に足さない）と決める。
  そうしないなら、主張をセルに限定する。target の計算（S ∪ D で前後どちらかにセルがある位置）は、
  `barrier_targets`（`journal/mod.rs` L1334）の `MergeClearing` と同じく適用前に出せる。group 全員を target にする既存の上位集合とも整合する。

### m3（Minor）: § 1.1 と Q2 (A) の h3 が数式セルで食い違う

- § 1.1 では、数式セルも `cm`/`vm`/`t` を保ち、落とすのはキャッシュだけである。Q2 (A) の note 案は「h3 drop for formulas」で、
  Q3 の h3 は `t`, `cm`, `vm`, キャッシュを含む。`cm` を持つ数式は配列（動的配列）なので § 1.4 で拒否される。
  したがって実害は `vm` と `t="str"` くらいだが、どちらに揃えるかを一文で書く（「キャッシュを表す部分（ADR-0003 の strip と同じ）を落とす」など）。

### nit

- `ExternalReference` は Excel の用語では外部ブック参照を指すので紛らわしい。`Referenced` か `ReferencedFromOutside` がよい。

## Q1・Q2 について（決定はしない）

- Q1: 3 案の並べ方は owner が比べられる形になった。(C) は fail-closed の方針（ADR-0018、ADR-0024 Q2）に沿っており、推奨として筋が通る。
  ただし M1 を直すまでは「stale にならない」が成り立たない。M2 を直すまでは「(A) より少し多いだけの実装」と
  「実用上の拒否率」が評価できない。(A) は今のままで実装できる。
- Q2: (A)/(B) の分け方は妥当で、(A) の推奨にも無理はない（m1 の論点を足すとよい）。
  Q2 の答えは Q1 から独立している。

## 判定

converged: **no**（Blocker 0 / Major 2 / Minor 3 / nit 1）
