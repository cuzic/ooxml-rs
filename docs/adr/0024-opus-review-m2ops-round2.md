# ADR-0024 post-acceptance note「Three ops for ADR-0039 M2」レビュー（Opus, round 2）

対象: `docs/adr-0024-m2-ops` @ `834d58db`（PR #844）。round 1 の各指摘について、改訂した note をコードと照合した。

## 結論（先に）

round 1 の B1、M1、M2、m1–m4、n1、n2 は解消した。M3 は拒否で決着したが、拒否の条件が「表が**無い**」だけになっている。
`cellStyleXfs` の要素はあるが項目が 0 件の Base では registry が表の無い Base と同じに扱うので、M3 と同じ誤りが残る（新 M1）。
直すのは一言で済む。そのほかに新しい Blocker と Major は無い。
**converged: no**（Blocker 0 / Major 1）。新 M1 だけを直せば次のラウンドで収束する見込み。

## 前ラウンドの解消状況

- B1: 解消。(i) `BaseStyleCounts` に `cell_style_xfs` と `cell_styles` を加える。(ii) session の `cellStyleXfs` を根として扱い、表の順で先に走査して id を書き直す。
  (iii) 件数が増えたら Base node に戻さない。(iv) R4 の文を直す。いずれも `compact_styles_inner`（`registry/styles.rs` L2440 以降）に対して実装できる形で書かれている。
  `cellStyleXfs` 項目自体は並べ替えないので、session の `cellXfs/@xfId` は書き直さなくてよいことも確かめた。
  3 つの固定ケースと 2 つの変異も揃っている。
- M1: 解消。target、key、changed set は anchor だけになった（§4.4 と `journal/mod.rs` L973–977 に一致）。`Fast.eligible = false` も明記された。
  C5 と J1d は `result_range()` まで広げる。
- M2: 解消。content seed が census 上の配列 anchor なら、その `result_range()` も seed にする。固定ケースと変異もある。
  `result_range()` が返すのは `Array`/`DataTable` だけ（`census.rs` L90–95）なので、動的配列は対象に入らない。「動的配列は別 Issue」という切り分けとも合う。
- M3: 拒否を選んだ。ただし条件に穴がある（新 M1）。
- m1: 解消（`xfId` を現在の件数で検査する）。
- m2: 解消（`StyleTableFull` と `hidden`）。
- m3: 解消（事前検査を `plan_dynamic_formula` と同じ形の共通の planning 関数にまとめる）。
- m4: 解消（R4 の文と `workbook_scoped()`）。
- n1: 解消（`content_style_same` を理由にした）。
- n2: 解消（truncation は末尾を切るので、使う側だけが残ることはない）。

## Findings

### M1（Major）: `cellStyleXfs` の要素があって項目が 0 件の Base は拒否されず、round 1 の M3 と同じく既存セルの見た目が変わる

- 根拠: registry は `cellStyleXfs` を `Table::read` で読む。項目が 0 件なら `csx.count == 0` で、既定スタイルは `cellXfs[0]` から取る（`registry/styles.rs` L1374–1377）。
  これは表が無い場合と同じ扱いである。note の拒否条件は「`cellStyleXfs` か `cellStyles` の**表が無い**」なので、`<cellStyleXfs count="0"/>` の Base は拒否されない。
  `add_named_style` の 1 件目は index 0 になり、`xfId` が 0 か省略のすべての `xf` の親になる。shadow と sequential は同じ結果になるので、oracle 1 は通る。
- 修正案: 拒否条件を「`cellStyleXfs` に読める項目が無い（要素が無い、または 0 件）」にする。`cellStyles` は index を持たないので、要素が無いだけなら拒否しなくてもよい。
  固定ケースとして `<cellStyleXfs count="0"/>` の Base に対する Err ⇒ byte-identical を加える。

### m1（Minor）: oracle 1 の cache 述語の変更は配列 anchor に限ると書く

- 根拠: note は「content が変わった anchor の結果セルを、content が違うセルとして数える」と書くが、どの anchor かを限っていない。
  動的配列の anchor まで含めると、別 Issue に回した seed の差（Journal は anchor 1 セル、sequential はシートの終わりまで）が、既存の動的配列のケースで Journal 側の失敗として出る。
- 修正案: 対象を「`result_range()` を持つ anchor（`Array`/`DataTable`）」とし、R3 の seed 規則と同じ範囲に揃える。

### n1（nit）: `dimension` の規則の対象

- 根拠: 「changed set にある配列 anchor」には、Base の配列 anchor にスタイルだけを書いた場合も含まれる。
  sequential はスタイルだけの書き込みでは `dimension` を配列の範囲まで広げない（`worksheet.rs` L446–448 は `CellOp::ArrayFormula` のときだけ広げる）。
  `dimension` 述語は広い側を許すので出力の誤りではないが、sequential の規則とずれる。
- 修正案: 「この session の配列書き込みで content が変わった anchor」と書く。

### n2（nit）: R3 の strip-later の walk

- 根拠: `calc_strip_deps` の `later` の walk も seed を `Rect::cell` で作る（`edit.rs` L1611–1616）。
  今の Journal は cache 付きの書き込みを plan しないので `cached` は空で、影響は無い。
- 修正案: 実装では、content の walk と `later` の walk が seed の矩形を作る helper を共有すると書く。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 1 / nit 2）
