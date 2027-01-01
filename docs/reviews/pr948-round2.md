# PR #948 レビュー（Opus, round 2）

対象: impl/pptxgenjs-autopage @ 8bc07285fda43d2b5bbb685a49022ed74f533474

## 結論（先に）

M1、m2、nit1 は挙動として直っている。Q1 のうち、rowspan だけの行は直っている。
しかし、空のページを拒否するのは最初のページだけで、途中のページが空になる入力では、表の無いスライドを黙って作る。
上流 v4.0.1 はこの入力で `Array expected!` を投げる。Q1 で決めた方針（上流が例外になる入力は拒否する）にも、note の記述にも合わない（M1）。
round 1 で私は「空になるのは最初のページだけ」と書いたが、それは誤りだった。
今回は #950 で devDependency になった pptxgenjs@4.0.1 を実際に動かして比べ、この入力を見つけた。
マージコミット 314e67d5 の remerge-diff は、ADR-0037 末尾の 2 つの note の並べ替えだけだった。
Open questions の 2 つの扱いは、マージを妨げない。**converged: no**（Major 1）。M1 を直して CI が緑になれば、マージしてよい。

## 前ラウンドの解消状況

| 指摘 | 状態 |
|---|---|
| M1（ページごとの既定の黒） | 解消。実物の上流と比べて、ページごとの色が一致した（下のプローブ）。一致しないのは、note に書かれた 1 種類だけ（m1） |
| Q1（rowspan だけの行） | 解消。呼び出し時に `INVALID_VALUE`（`rows[N]`）で拒否する。model テストで、何も記録されず（`calls.length === 0`、plan が変わらない）、base も変わらないことを確かめている。実物の上流と比べても、例外になる入力は一致した |
| Q1（空の最初のページ） | 一部だけ解消。最初のページは拒否する。途中のページは直っていない（M1） |
| m1（note の置き場所） | 解消。「Refused here」の箇条に移り、上流が例外になることも書いてある。ただし記述が「first row」だけに限られている（M1） |
| m2（section） | 解消。増えたスライドが、普通の `addSlide()` と同じ section に入るテストがある。`Default-N` の衝突は `slide.addTable` の拒否になり、plan も base も変わらないテストがある |
| nit1 | 解消。trace は autoPage のときだけ作る |

## 調べたこと（プローブ。コミットしていない）

- **実物の上流との比較。** pptxgenjs@4.0.1 は #950 で packages/pptx の devDependency になったので、実際に動かした。
  同じ入力を上流の `addTable` と、この PR の `tablePages` に通し、次の 3 つを比べた。
  上流は `_slides[i]._slideObjects` の表を見た。
  - ページごとのセルの文字（空白は除く）
  - ページごとの既定の色（上流は表の `options.color`、ours は run の `color`）
  - どちらが例外になるか

  入力は round 1 と同じ種類（改行、CRLF、run の配列、数値、セルと run のリンク、colspan、rowspan、`[]` の行、rowH、y、autoPageSlideStartY、weight、colW）。
  - **文字のページ割り**: 1.2 万件（複数ページは 2,300 件）で一致した。食い違いは 0 件。
  - **色**: 食い違いは、セルに `options.hyperlink` があり、そのページではそのセルが補い（run が無い）になる場合だけだった（約 1.5%）。それ以外は 0 件。
  - **例外**: 上流だけが例外になる入力が、3,000 件あたり 44 件あった。すべて `Array expected!` で、M1 の入力である。
    `check(part || pages.length, …)` を `check(part, …)` に変える（手元の変異）と、この 44 件は 0 件になる。この PR だけが例外になる入力も 0 件のままだった。
    model テストは 158 件すべて通る（変異は戻した）。
- 手元: `node --test packages/pptx/test/pptxgenjs-*.test.mjs` は 192 pass（wasm は同じ SHA でビルドしたもの）。
  CI の `PPTX package tests` と `PPTX PptxGenJS harness and scoreboard` は pass。Rust のジョブと libreoffice は、レビュー時点でまだ走っていた。
- **314e67d5 の `git show --remerge-diff`**: 対象は `docs/adr/0037-pptxgenjs-compatible-api.md` だけだった。
  衝突の両側（main の「Criterion 5 harness and scoreboard (M1 part)」と、この PR の「M2 unit 3 — autoPage」）の本文は、そのまま残っている。
  順番を main の note が先になるように入れ替えただけで、文言は変わっていない。
- **`slide.newAutoPagedSlides`**: slide model の facade（`index.mjs` の `facade`）は、知らないプロパティを読むと `UNSUPPORTED_API` を投げる。黙って `undefined` を返すことはない（fail closed）。

## Findings

### M1（Major）: 途中のページが空になると、表の無いスライドを作る。上流は `Array expected!` を投げる

- 根拠: `auto-page.mjs:181` の `check(part || pages.length, api, 'autoPage', true)` は、最初のページが空のときだけ拒否する。
  途中のページが空になる例: あるセルの最初の推定行が単語を持たない（最初の単語が CPL より長い。`src/gen-tables.ts:146-151`）。
  そして、繰り返しヘッダーが無く、1 ページに 1 周しか入らない（たとえば `autoPageSlideStartY` が `h` に近い）。
  このとき上流の `getSlidesForTableRows` は空の `rows` を返し、`addTable([])` が投げる（`src/gen-objects.ts:746-749,982`）。
  この PR では `part` が `null` になり、`addTables` は表の無いスライドを追加する。
  再現（実物の上流で例外になることを確かめた入力）: 3 列・9 行の表に `{ autoPage: true, margin: 0, h: 1.65, autoPageSlideStartY: 1.5, colW: [2, 1, 0.5] }` を渡す。
  2 列目と 3 列目は、幅に入らない長い単語（`dddddddddd`）を含む。この PR は 99 ページを返し、そのうち 3 ページが `null` になる。
  ランダムな入力では、3,000 件あたり約 44 件がこれに当たる。
  Q1 で決めた方針（上流が例外になる入力は、呼び出し時に `INVALID_VALUE` で拒否する）にも、note の「a first row whose first line does not fit on the first page」にも合わない。
- 修正案:
  - `check(part, api, 'autoPage', true)` にする。どのページでも、空なら拒否する。
  - note の箇条を「a page that gets no row（upstream then calls `addTable([])`…）」に直す。
  - 途中のページが空になる入力で、拒否すること、何も記録されないこと、base が変わらないことを確かめるテストを足す。
    上の入力を小さくしたものでよい。たとえば 1 列で colW が 0.5、`'dddddddddd'` の行があり、`h` と `autoPageSlideStartY` で 1 ページに 1 行しか入らない表。

### m1（Minor）: 既定の黒の判定で、補ったセルの `options.hyperlink` を数えない差が、「Known differences」の箇条に無い

- 根拠: 上流はページの行を `JSON.stringify` して `hyperlink` を探す（`src/gen-objects.ts:833`）。
  そのため、そのページで補いになったセルでも、セルの `options.hyperlink` があればリンク付きと数え、黒を付けない。
  この PR は、実際にリンクを持つ run だけを数える。実物の上流との比較で、色の食い違いはこの場合だけだった。
  note は本文の段落でこの差を述べているが、「Known differences from upstream」の箇条には入っていない。
- 修正案: 次の 2 つのどちらか。
  (a) 上流に合わせる。ページの各断片の元のセルに `options.hyperlink` があれば、そのページをリンク付きと見る。
  (b) 「Known differences」の箇条に 1 行足す。

## Open questions の扱い（coordinator の決定）について

- **`Default-1` の後で前の section に `addSlide` すると §4b で拒否する**: マージを妨げない。
  §4b で決めた既存の拒否が、呼び出し時に、何も記録せずに起きるだけである（fail closed）。autoPage で新しく持ち込んだ差ではない。
  上流も、増えたスライドを `Default-1` に入れる（`src/pptxgen.ts:697-710`）。
- **`newAutoPagedSlides` は follow-up の Issue にする**: マージを妨げない。読むと `UNSUPPORTED_API` になり、黙って壊れることはない。
  PR 本文は「ours ではここで `TypeError`」と書いているが、パッケージの facade の挙動は `UNSUPPORTED_API` である。
  harness の代理オブジェクトで `TypeError` に見えるのかもしれない。Issue には facade の挙動で書くとよい。
- マージの判定: M1 を直し（コード 1 行、note、テスト 1 件）、CI が緑になれば、マージしてよい。
  M1 の修正は、Blocker または Major が出たラウンドの修正なので、再レビューする。小さな修正なので、確認は短くて済む。
  m1 は follow-up に回してよい。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
