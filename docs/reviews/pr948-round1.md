# PR #948 レビュー（Opus, round 1）

対象: impl/pptxgenjs-autopage @ 6c52252c7a9ac249d0d3f4dca3f0db2fc26bd833

## 結論（先に）

作り直しの方式は効いている。正規化を 1 回だけ通し、その結果を位置で切り出して配るので、ページに分けても run・リンク・改行・書式は変わらない。
ランダムな入力で、分割した断片をつなぐと分割しない表と一致することを確かめた。ページ割りも、上流 v4.0.1 を手で写した参照モデルと、
調べた範囲ではすべて一致した。m2u3 の 6 件は回帰テストになっていて、どれも通る。
ただし、既定の黒（default black）の決め方が上流と違う。上流はページごとに決めるが、この PR は表全体で決めている。
この差は「既知の差」に書かれていない（M1）。**converged: no**（Major 1）。

## 前ラウンドの解消状況

round 1 なので前のラウンドは無い。#946（`docs/reviews/m2u3-loop-failure.md`）の 6 件は次のとおり。

| # | 入力 | 状態 |
|---|---|---|
| 1 | `rowH` と `autoPageRepeatHeader` | 解消。`src/gen-xml.ts:259-268` どおり、各ページで rowH を 0 番目から数え、足りない行は `Number(rowH)`、それも無ければ h の等分になる。model テストは単一値と複数値の両方 |
| 2 | 数値 run 自身のリンク（slide 99） | 解消。plan に残り、e2e で `LinkSlideNotFound`・出力なし・base 不変 |
| 3 | 数値 run がセルから継承したリンク | 解消。同上 |
| 4 | 補いの run が上書き済みのセルリンクを復活させる | 解消。補いは run の無い段落になった |
| 5 | 続きのページの補いにセルリンクが付く | 解消。同上。e2e で書き出せる |
| 6 | CRLF を分けると CR が残る | 解消。改行は `normalize.mjs` の分割（`/\r*\n|\r/`）だけを使う |

## 調べたこと（プローブ。コミットしていない）

- **分割しても中身が変わらないか。** 断片に元の行番号と段落番号を付けた auto-page.mjs の写しを使い、同じセルの断片をページ順につないだ。
  それを、同じ呼び出しを autoPage なしで `tableObject` に通した結果と比べた。比べたのは段落の属性と、run の属性（リンク・色・太字など）と文字で、
  隣り合う同じ属性の run はまとめてから比べた。入力はランダムに作った:
  `\n` `\r\n` `\r` `\n\n`、前後の空白、空のセル、`{ text: [] }`、数値のセル、数値の text（0 と 42.5 を含む）、run の配列の中の改行と breakLine、
  run ごとの数値、セルと run の両方のリンク（url、slide、空の url）、表の hyperlink、align と bullet の切り替え、色、rowH の配列と数値、
  repeatHeader と HeaderRows（0 から 2）。4 つの seed で計 1.9 万件、そのうち 1.1 万件は複数ページになった。食い違いは 0 件。
  run の切り出し位置を 0 にする変異を入れると 765 件が落ちるので、このプローブは変異を見分けられる。
- **上流とのページ割り。** 上流 v4.0.1 の `src/gen-objects.ts:731-982` のうち autoPage に関わる部分と、`src/gen-tables.ts:16-503` を手で JS に写して参照モデルにした。
  pptxgenjs@4.0.1 は packages/pptx の devDependency ではないので、上流のコードは実行していない。
  比べたのは、ページ数、ページごとの行数、セルごとの文字（空白は除く）。入力はランダムに作った:
  colspan（全列）、rowspan 2、rowH、y（0、0.3、0.6、1、5）、autoPageSlideStartY（0、0.7、1.5、5）、LineWeight（±0.5、-1、3）、
  CharWeight（±0.5、-2.3、-3、2）、colW の配列、セルの margin（インチとポイント）、fontSize。
  計 2.8 万件で食い違いは 0 件。rowspan がページをまたぐ入力は、この PR では拒否される（約 18%）。これは比較から外した。
  `Math.min(y / EMU, 0.5)` を `max` に変える変異を入れると 55 件が落ちる。
- 手元: `node --test packages/pptx/test/pptxgenjs-*.test.mjs` は 189 pass（wasm は同じ SHA でビルドしたもの）。
  CI では `PPTX package tests (Node 26)`（ci-node.sh の e2e を含む）と Rust のジョブが通っている。

## Findings

### M1（Major）: 複数ページになると、リンクの無いページに既定の黒が付かず、上流と違う。しかもこの差は「既知の差」に書かれていない

- 根拠: 上流はページごとに `newSlide.addTable(slide.rows, opt)` を呼ぶ（`src/gen-objects.ts:982`）。その呼び出しの中で
  `JSON.stringify({ arrRows }).indexOf('hyperlink') === -1` ならば `opt.color = DEF_FONT_COLOR` とする（`:833-835`）。
  表のどこかにリンクがあっても、リンクの無いページには黒が付く。
  この PR は表全体を 1 回だけ正規化する（`normalize.mjs` の `linked`）。そのため、表のどこかにリンクがあると、どのページの run にも `color` が付かない。
  プローブ: `[[{text:'L', options:{hyperlink:{url}}}], ['A'], …, ['G']]`、`{ autoPage:true, w:1, h:1.65, margin:0 }` は 3 ページになる。
  どのページの run も `color` が無い。上流では 2 ページ目と 3 ページ目が `000000` になる。
  既定のテーマ（dk1 が黒）では見た目が変わらない。しかし、この PR の主な用途である既存テンプレートへの追加で、tx1 が黒でないテーマだと文字の色が変わる。
  python-pptx で読むと `font.color` の有無も違う。note の「Known differences」にこの差は無い。
- 修正案: 次の 2 つのどちらか。
  (a) 上流に合わせる。表全体がリンク付きで 2 ページ以上になるときは、ページごとにそのページの行（繰り返したヘッダーを含む）を見る。
  リンクが無ければ、そのページの run の写しに `color ??= { rgb: '000000' }` を付ける。
  1 ページのときは表全体の判定と同じになるので、`autoPage on one page plans exactly the ordinary table` は変わらない。
  どの行を「リンク付き」と見るかには細かい差がある。上流は、補ったセルの `options.hyperlink` も数える。この扱いは note に書く。
  (b) 意図した差として「Known differences」に書く。描画が変わるので、こちらを選ぶなら owner に確認する。
  どちらの場合も、3 ページの表で 2 ページ目以降の色を固定するテストを付ける。

### m1（Minor）: 空の最初のページは上流では例外になる。note はそれを「既知の差」ではなく「Refused here」の段落に書いている

- 根拠: 最初の行の最初の 1 行が最初のページに入らないときがある（たとえば `y` がスライドの下端に近いとき）。
  このとき上流の `getSlidesForTableRows` は最初のページを `rows: []` で返す。そのため `newSlide.addTable([], …)` が
  `addTable: Array expected!` を投げる（`src/gen-objects.ts:746-749`）。
  この PR は呼び出しを受け付け、元のスライドには表を置かずに続きのページを作る。
  note では、この件が「Refused here: …」の段落の最後にある「An empty first page leaves the slide without a table.」の 1 文だけになっている。
  受け付けていることと、上流が例外になることが読み取れない。
- 修正案: 「Known differences」の箇条に移す。「upstream throws `Array expected`; here the first slide gets no table and the rows continue on the next slide」と書く。
  受け付けてよいかは、下の owner 判断 Q1 と同じ種類の問題なので、一緒に決める。

### m2（Minor）: autoPage で増えるスライドの section について、振る舞いのテストも、`Err ⇒ 何も記録しない` のテストも無い

- 根拠: `index.mjs` の `addTables` は、ページを配る前に `sectionOf(sections)` を呼ぶ。読み込んだデッキに `Default-N` という名前の section が既にあると、
  ここで拒否になる（`index.mjs:221`）。コードを読むと、拒否の前には何も変えていない。しかしテストが無い。
  「増えたスライドが既定の section に入る」ことを確かめる正常系のテストも無い。
  そのうえ、拒否のエラーの `api` が `pres.addSlide` になり、実際に呼んだ `slide.addTable` と合わない。
- 修正案: 次の 2 つのテストを足す。
  (1) 読み込んだデッキで section の名前が衝突すると、addTable が拒否し、plan が変わらず、base も変わらない。
  (2) 増えたスライドが、ほかの `addSlide()` と同じ section に入る。
  エラーの `api` をどうするかは note に 1 行書く。

### nit1: autoPage が無い addTable でも trace を作っている

- `tablePages` は `autoPage` が偽でも `tableObject(rows, o, size, trace)` に trace を渡す。`o.autoPage ? [] : undefined` にすれば、通常の表で要らない記録をしない。

## owner の判断が要る項目

- **Q1（rowspan だけの行、空の最初のページ）**: どちらも、上流 v4.0.1 では例外になる入力を受け付ける差である。
  rowspan だけの行（`[]`）では、`src/gen-tables.ts:412,470` で `srcCell` が undefined になり TypeError になる。
  空の最初のページは m1 のとおり。
  ADR-0037 で owner が既に認めた差（決定 3）は「上流の出力の癖を真似しない」というものである。「上流が失敗する呼び出しを成功させる」ことは、そこに含まれない。
  §5（fail closed）に照らすと、実装だけでは決められない。
  受け付けた場合の出力は、そのページを普通の表にしたものと同じになり、span の検査も通っている。なのでレビューとしては受け付けてよいと考える。
  ただし owner の確認が要る。確認が取れるまでの安全な既定は `INVALID_VALUE` で拒否すること。
- **数値 run を残すこと**: 実装で決めてよい。上流が文字を黙って落とすのは autoPage のときだけで、autoPage の無い addTable では残す。
  文字を落とすのは上流の不具合で、決定 3 の「上流の不具合は真似しない」に入る。リンクも検証するので、`LinkSlideNotFound` で失敗する（fail closed は保たれる）。
  note の書き方（「Known differences」の 1 つ目の箇条）も正確である。
- M1 を (b)（意図した差として残す）で直す場合は、owner の確認が要る。

## ADR-0037 note の正確さ

- 行数の見積もり（CPL、セルの fontSize と 12pt、繰り返したヘッダーは高さを使わない、最後の列でだけ行の高さを足す、空の run 配列は 1 行と数える、
  rowH をページごとに 0 から数える）は、上流のコードと参照モデルの両方と一致する。
- 「the default black colour come from one normalization of the whole table」は、実装の説明としては正しい。しかし上流との差であることが書かれていない（M1）。
- 空の最初のページを書いている場所が違う（m1）。
- `Err ⇒ 出力なし・base 不変` は、次の 3 つで確かめた。
  呼び出し時の拒否（option、span、16 MiB）は model テストにある（`calls.length === 0`、plan が変わらない、base が変わらない）。
  write 時の `LinkSlideNotFound`（数値 run が自分で持つリンクと、セルから継承したリンク）は e2e テストにある（reject し、base が変わらない）。
  section が衝突したときの拒否にはテストが無い（m2）。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）
