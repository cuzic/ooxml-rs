# PR #183 レビュー（Opus, round 1）

対象: impl/xlsx-ej-c4b @ 5eda40d8b7fe3f5b026c8da698c5bca57f27a35b

## 結論（先に）
`styleSheet` のテーブルに空白やコメントの子がある Base（インデントされた `styles.xml`。同梱 fixture の
`poi/52348.xlsx` もそう）では、survivor が Base の項目の間に挿入される。その結果、Base の `xf` と
フォントの番号がずれ、`Ok` のまま Base の `xf` の属性が書き換えられる（B1）。
コンパクト化のロジック（参照の収集、正準順、`numFmt` の振り直し、`@count`、m1、registry の再活性化）は、
空白のない Base では正しく、同梱の 11 テストと手書き変異も意図どおりに働く。
converged: **no**

## 前ラウンドの解消状況
（round 1 のため該当なし）

## Findings

### B1（Blocker）: 子の位置を項目の番号とみなしており、インデントされた Base で Base の項目を並べ替え・上書きする
- 根拠: `crates/ooxml-xlsx/src/registry/styles.rs` の L1764
  `insert_element_at(&[table_pos], base_count + k, …)`、L1821（`numFmts`）、
  L1836 `lens_mut_at::<NumberingFormat>(&[table_pos, base.numfmts + pos])`、
  L1859 `lens_mut_at::<CellFormat>(&[table_pos, base.cell_xfs + pos])` は、どれも
  「`base_count + k` 番目の **子**」を「`base_count + k` 番目の **項目**」とみなしている。
  一方 `insert_element_at` と lens のパスは、テキストを含む子の位置（`RawNode::children`）を取る。
  `Table::read` は空白テキストを無視するため、こうしたテーブルも `stable` と判定され、コンパクト化の対象になる。
  プローブ（リポジトリ外、コミットしない）:
  1. `Workbook::new()` の `styles.xml` で、各項目の前に `\n  ` を入れたもの。`Z9` を bold、`A2` を italic
     （後ろのセルから順に書く。T2 と同じ手順）にして `compact_styles` → `Ok`。
     出力の `<fonts>` は `[italic, bold, 既定]` で、`<cellXfs>` は `[bold xf, 既定 xf, Base xf0(fontId=0→italic)]`。
     Base の `xf 0` が 2 番に移り、`s` のないセルはすべて italic になる。
     `A2`（s=1）も bold を指す。
  2. `poi/52348.xlsx`（同梱）に同じ 2 つの書き込みをする → `Ok`。session の 2 つの `xf` が
     Base の `xf 17` の直後（子の位置 34）に挿入され、Base の `xf 17..34` の番号が 2 つずつずれる。
  3. `<cellXfs>` の直後だけに空白を入れた Base で、`A1` に `numFmt "0.0\"x\""`（164）を書き、
     同じコードの dxf を追加する（dxf が 164 を再利用する）。そのあと `compact_styles` → `Ok`。
     出力では Base の `xf 0` が `numFmtId="165"` に書き換えられ、session の `xf 1` は
     `numFmtId="164"` のまま残る。`numFmts` にあるのは 165 だけなので、この参照はぶら下がる。
     書き換え用の lens が Base の項目に当たったためである。
  - 並べ替えずに id だけを書き換える経路で、lens の位置が空白テキストに当たると `Err` になる。
    そのときは、`numFmts` やほかのテーブルに加えた変更が木に残ったまま、古い `reg` が戻される。
    つまり「Err ⇒ 無変更」も破れる。
  - テストはすべて `Workbook::new()` の詰めた Base を使っており、この経路を通らない。
- 修正案: テーブルの項目について「項目の番号 → 子の位置」の対応を毎回 `table_entries` から引く。
  挿入は最後の Base 項目の子の位置の直後に置き、id の書き換えも survivor の子の位置で行う。
  空白・コメント入りの Base（`poi/52348.xlsx` と、手で作ったインデント版）について、
  並べ替え・`numFmt` の振り直し・`xf` の id 書き換えの 3 経路のテストを足す。
  Base の項目のバイトと番号が変わらないことを確かめる。

### m1（Minor）: dxf がセルの `numFmt` id を再利用すると、survivor が自分の id から追い出される。oracle 11 の差がセル側にも出る
- 根拠: `dxf_num_fmt` は `custom_codes` を見て、session のセルの `numFmt` と同じ id を使う
  （styles.rs `dxf_num_fmt`）。コンパクト化は dxf のすべての id を `reserved` に入れる。
  そのため、ノイズのない履歴でも、セル `X`（164）と同じコードの dxf `X`（164）を作ると、セルの `numFmt` が 165 に移る。
  F =「`A1` に X、dxf X」と、L =「ノイズの `numFmt` Y（164）とその書き戻し、`A1` に X（165）、dxf X（165）」を比べる。
  F ではセルが 165・dxf が 164、L ではセルが 164・dxf が 165 になり、`numFmts` と `cellXfs` のバイトも違う。
  ADR の注記「残る oracle-11 の差は dxf の `numFmt` id」はこの差を含んでいない。
  これは owner の決定（dxf の id を飛ばす）どおりの帰結で、壊れたファイルにはならない。
- 修正案: 注記にこの場合を書き足す。あるいは、survivor と同じコードを持つ dxf の id は、その survivor 自身には予約扱いしない（owner 判断）。

## 確認したこと（問題なし。空白のない Base で）
- 正準順（`col` → 各 `row/@s` → セル）、Base の項目を不変に保つこと、2 つの survivor が session のフォントを共有する場合、
  捨てた `xf` だけが参照する `numFmt` が消えること、dxf の id を前後どちらで作っても飛ばすこと（T4 と P3）。
- `@count`: 無い場合は無いまま、古い値は直し、新しいテーブルが空になれば取り除く。m1 の Base ノード戻しは
  session の dxf があるときと、古い `@count` があるときに抑止される。`reset_part` が拒否したときは変更しない。
- 再活性化した registry は出力を新しく開いたものと同じになり、後の書き込みは survivor に dedupe される（T7）。
  書き換えのないシートは clean のまま（T10）。
- 手書きの変異: dxf の id を予約しない → T4 が落ちる。m1 で `stale_appended` を無視する → T6 が落ちる。
  `numFmts` の canonical 判定から振り直しの条件を外す → 落ちない。ただし、空白のない Base では id の書き換えが
  別に走るので等価な変異であり、テストの穴ではない。
- ほかの open PR: #182 が `docs/adr/0024-xlsx-edit-journal.md` に触れる（衝突は注記の位置程度）。

## 判定
converged: no（Blocker 1 / Major 0 / Minor 1 / nit 0）
