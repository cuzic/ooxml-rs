# ADR-0041 レビュー（Opus, round 4）

対象: `docs/adr-0041-move-range` @ `3bc9a6ce`（PR #895, draft 4）

## 結論（先に）

converged: **no**。round 3 の Major 3 件は解消した。§ 2.1.1 は登録簿の L1–L74 を漏れなく分類し、重複もない（L32 は組み込みの名前だけを分けている）。
既定の分類（Scan）も書かれ、走査の基準は lexer が出す参照トークンになった。u20 の欄も正しい。
ただし、参照トークンへ切り替えたことで新しい Major が 1 件ある。共有数式（shared formula）のメンバーは本文を持たないため、
マスターの本文だけを lex すると、メンバーが読む参照が走査されず、受理したあとも古いまま残る。修正は 1〜2 文で済む。
Q2 は答えられる状態にある。Q1 も、選択肢の比較と推奨の理由は変わらないので、M1 の修正と並行して owner に聞いてよい。

## 前ラウンドの解消状況

- M1（CF/DV の数式が Position）: 解消。`$` を含む参照は sqref の全セルで評価した和集合として走査し、
  `$` のない参照は (C) の「References left stale」の欄に書いた（round 3 の修正案 (i) と (ii) を組み合わせた形）。
  理由の文と「Later change」の欄に残った不正確な点は下の m1 に書く。
- M2（ADR-0003 の先行セルを基準にしていた）: 解消。lexer の参照トークンで判定し、`SUBTOTAL`/`XLOOKUP`/UDF/`ca="1"` も
  ほかの数式と同じく走査すると明記した。「Work beyond (A)」の欄からも `formula::precedents` が消えている。
- M3（分類のない行）: 解消。L1–L74 を照らし合わせた（ADR-0018 L596–669、`locations.rs` L216–289 の `OPERATION_RULES`）。
  どの行もちょうど 1 つの分類に入っている（L32 だけは組み込みの名前 3 つが Position で、残りが Scan）。既定は Scan である。
  分類の中身は、下の m2 と m3 を除いて妥当である（L35–L38、L43、L57 はテーブルの拒否で、L39–L41 は 1.2 で扱われる。
  L49/L51/L64 は名前を経由するので、L32 の走査か 1.4 の拒否で扱われる）。
- m1（u20 の欄）: 解消。下の確認を参照。
- nit（`t`）: 解消（§ 1.1 が「the cached `<v>` and `t`」になった）。
- nit（組み込みの名前）: 解消（`Print_Area`/`Print_Titles`/`_FilterDatabase` を Position にし、`Criteria`/`Extract`/`Consolidate_Area` を Scan にした）。

### u20 の確認（`bindings/python/tests/openpyxl_compat/corpus/upstream/u20_editing_move_range.py`）

- 1 回目は S = D4:F10、D = F3:H9。G4:H9 は D \ S に入る。G10:H10 は S の行の範囲にも D の列の範囲にも入らず、
  A10:C10 を読む。S ∪ D と交わらないので受理する。正しい。
- 2 回目は S = G4:H10、D = H5:I11。数式が残っているのは G10/H10 だけで、どちらも S の中にある。
  translate により、移動先は H11 `=B11+C11`、I11 `=D11*2` になる。R1 は S ∪ D（G4:I11）と交わらないので受理する。正しい。

## Findings

### M1（Major）: 共有数式のメンバーが読む参照を走査しない。受理したあと、その参照は古いまま残る

- 根拠: draft 4 は Scan の場所を「read with the formula lexer (the reference tokens it finds)」と定めた。L4 の構文は
  ADR-0018 L599 で「shared: `Formula(master)`」とある。メンバーの `<f t="shared" si=…/>` は本文を持たず、
  その参照はマスターのトークンをメンバーの位置へずらしたものになる。ADR の本文はこれに触れていない。
  - 再現例: C1:C100 が共有数式で、マスターは C1 `=A1*2`、`@ref="C1:C100"` とする。`A50:A60` を右へ 5 列動かす。
    マスターのトークン `A1` は S ∪ D（A50:A60 ∪ F50:F60）と交わらないので受理される。その結果、C50:C60 は空になった A50:A60 を読む。
    1.4 の共有数式の行は、グループが S ∪ D と交わる場合しか扱わないため、この例は拾わない。
  - 頻度: ADR-0018 L212 によると、コーパスには `t="shared"` のセルが 19,558 個、マスターが 359 個（48 ファイル）ある。
    Excel が保存するファイルでは普通の形である。(C) が約束する「none among the Scan places」は、この経路で崩れる。
  - 同じ穴がもう 1 つある。相対参照を含む定義名（ADR-0003 §2.3 f）は、使う側のセルを基準に評価される。
    そのため、名前の本文のトークンを 1 回走査するだけでは足りない。
- 修正案: § 2.1.1 に 1〜2 文を足す。「共有数式は、各メンバーの位置へずらしたトークンを走査する。トークンを
  グループの `@ref` 全体に広げた和集合で判定してもよい（CF/DV の `$` の参照を sqref の全セルで取るのと同じ扱い）。
  移動するシート上で相対参照を含む定義名は拒否する（または使う側のセルごとに評価する）」。Test oracles 2 に
  「共有数式のメンバーだけが S を読む」ケースを加える。

### m1（Minor）: CF/DV の `$` のない参照について、理由の文と「Later change」の欄が正確でない

- § 2.1.1 は「A reference with no `$` is evaluated at each cell of its `sqref`, which does not move, so it stays with the
  position」と書く。しかし、相対参照が指すのは sqref のセルそのものとは限らない。例えば A1:A10 の CF `=B1>0` は B 列を読む。
  `B1:B10` を動かしても (C) は受理し、CF は空のセルを読む。Excel の cut なら、この参照は追従する。
  「References left stale」の欄には書かれているので、owner には見える。一方、(C) の「Later change」の欄にある
  「(B) … changes only moves (C) refuses」は、この種類の参照については成り立たない。(B) なら書き換えるからである。
- 修正案: 理由を「自分のセルを指す相対参照は位置に属する」に直し、「Later change」の欄に「`$` のない CF/DV の参照を除く」と足す。
  別の案として、オフセットが (0,0) ではない相対参照も走査する規則にすれば、この例外自体がなくなる。

### m2（Minor）: 分類を行ごとに付けたため、位置を表す場所まで Scan に入っている（安全側の過剰拒否）

- L30 は、`objectPr/anchor` と `controlPr/anchor`（`Marker`、`locations.rs` L379–380）を `@linkedCell`/`@listFillRange` と同じ行に持つ。
  これが Scan になると、「A Scan place the lexer cannot read … refuses」により、フォームコントロールか OLE オブジェクトが
  1 つでもあるシートでは、move がすべて拒否されると読める。
- L21 の `xm:sqref`（スパークラインを置くセル。§ 1.2 では位置にとどまるもの）も Scan に入る。L27 の `scenarios/@sqref` も同じである。
- 修正案: 「Scan は行のうち `Formula`/`Range`/`Cell` の構文を持つ場所に適用する。`Marker` と、ホストを表す sqref
  （L21 の `xm:sqref`、L27 の `@sqref`）は Position とする」と 1 文足す。

### m3（Minor）: L6（データテーブルの `@r1`/`@r2`）を「moved or refused by § 1」としているが、入力セルは § 1 で扱われない

- 1.4 が拒否するのは、データテーブルの `ref` が S ∪ D と交わる場合だけである。入力セル（`r1`/`r2`）は `ref` の外にあることが多い。
  入力セルを動かしても受理され、`r1` は古い位置を指したまま残る。実ファイルでは 0 件（合成 1 件）なので、Minor とした。
- 修正案: L6 を Scan に移す（`Cell` として交差判定する）。

### nit

- L28/L50/L53 の範囲がどのシートを指すかは、L72 の `@sheet` で決まる。§ 2.1.1 では L72 が Position に入っているので、
  「L72 は値を変えないが、L28/L50/L53 を走査するときのシート名として読む」と書くと、ADR と実装の対応がはっきりする。
- L4 の「except those in `S` … and in `D \ S`」は、移動するシートの上のセルに限る、と明記するとよい。

## Q1・Q2 について（決定はしない）

- Q1: 3 案の比較、(C) の拒否の多さ、古いまま残る参照の欄は、draft 4 で実際と合うようになった（m1 の「Later change」の 1 句を除く）。
  M1 は (C) の走査の精度の問題で、(C) の費用と、どの選択肢が適しているかは変えない。したがって、owner に Q1 を聞くのと並行して直せばよい。
  Accepted にする前には、M1 を直す必要がある。
- Q2: 答えられる状態にある（round 3 から変更なし）。

## 判定

converged: **no**（Blocker 0 / Major 1 / Minor 3 / nit 2）
