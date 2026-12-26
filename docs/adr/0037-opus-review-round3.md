# ADR-0037 レビュー（Opus, round 3）

対象: `plan/pptxgenjs-compat-adr` @ `a3b4c340a7307f7194f00e123de89b771e396390`（PR #690, draft 3）

PptxGenJS は tag `v4.0.1`（`3c9ec1b6`）のソースとデモを読んで確かめた（実行はしていない）。

## 結論（先に）

round 2 の指摘（M1、m1–m5、nit1）はすべて文面で直った。ただし、M1 の直し方の前提が上流のデモと合っていない。
M1 のモジュール（`demo_text`、`demo_shape`、`demo_image`）は、**どのスライドも**見出しに `slide.addTable`（M2）を使う。
そのため「記録された API がすべて M1 のスライド」は 0 枚になり、M1 は上流のデモと 1 枚も比べずに完了する。
既存デッキのテスト（条件 7）も、M1 の時点ではデモを最後まで実行できない。
converged: no（Major 1）。

## 前ラウンドの解消状況

- M1（setup と条件 5 の不整合）: 文面は解消。マイルストーンごとの setup の表、setup の API を各スライドに記録する規則、
  `setup refused` の扱いが入った。ただし前提が成り立たない（新しい M1）。
- m1 解消: 拒否が合格になるのは、golden が同じ `code` の拒否を期待する場合だけ。Score と条件 5 で一致している。
- m2 解消: §4b に、先頭のスライドを `Default Section` に入れること（#680）と、それが known difference であることが入った。
- m3 解消: M1 の Rust の前提に、保存ごとの圧縮方式の選択が加わった。
- m4 解消: `load` 後に docProps を何も代入しなければ `core.xml`/`app.xml` を書かず `dcterms:modified` も保つ。
  何も足さない plan はバイト単位で同一（7(c)）。
- m5 解消: `<style>` と `style` 属性の `@import`・外部 `url(...)` に加え、`data:` も拒否する。上流デモの SVG
  （`common/images/*.svg`、`media.mjs` の `SVG_MASTODON_LOGO_BASE64`）が使うのは `#fragment` 参照だけで、この規則で拒否されない。
- nit1 解消: §2 の表と段落が分かれた。

## Findings

### M1（Major）: M1 のデモのスライドはすべて `addTable` を含み、M1 の比較対象が 0 枚になる
- 根拠: M1 の 3 モジュールの各スライドは、見出しを 1 行の表で書く。
  `slide.addTable([[{ text: "…", options: BASE_TEXT_OPTS_L }, BASE_TEXT_OPTS_R]], BASE_TABLE_OPTS)`。
  `demo_text.mjs:31, 115, 223, 333, 432, 470`（6 枚中 6 枚）、`demo_shape.mjs:40, 125`（2 枚中 2 枚）、
  `demo_image.mjs:37, 193, 246, 283, 304`（5 枚中 5 枚）。オプションは `colW`、セルの `border`、`margin`、`align`、`color`
  （`demos/modules/enums.mjs:19, 29-33`）。`addTable` は M2 なので、§ "Running a demo" の「記録された API とオプションが
  すべて M1 のスライド」は 0 枚になる。revision history は「M1 の score に入るスライドを列挙した」とするが、本文に一覧は無く、
  あるとしても空である。結果として次のことが起きる。
  1. 条件 5 の M1 は生成ケース（こちらが書いたもの）だけで満たされ、owner decision 5（上流のデモを互換テストの入力にする）が
     M1 では働かない。
  2. M1 の拒否（`addTable` は M1 では `UNSUPPORTED_API`）で、その 13 枚は golden の例外にも当たらず不合格のまま残る。
     スコアボードは M1 完了後も M1 モジュールを 0/13 と表示する。
  3. 既存デッキのテスト（§ "Existing-deck tests"、条件 7）は「各デモを上に実行」するが、M1 の時点ではどのデモも
     最初のスライドの `addTable` で拒否される。そのため (b) を比べる追加スライドが無く、条件 7 は M1 では満たせない
     （満たせると読むなら空の検査になる）。
- 修正案: 次のどちらかを選んで書く。
  (a) この見出しの形（1 行・文字列セル・`colW`・下罫線・`margin`・`align`・`color`）だけの `addTable` を M1 に入れ、
  そのオプションを contract で M1 にする。必要な Rust の前提（#682 のうち M1 に要る部分）を M1 の表に加える。
  (b) M1 は生成ケースだけで判定し、上流デモとの比較は M2 からと明記する。既存デッキのテストの M1 版は生成ケースで回す。
  (a) なら owner decision 5 を保てる。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
