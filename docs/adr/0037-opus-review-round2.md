# ADR-0037 レビュー（Opus, round 2）

対象: `plan/pptxgenjs-compat-adr` @ `3289c6813a0406c78144f3e3ea2308d51f1632a6`（PR #690, draft 2）

PptxGenJS の主張は round 1 と同じく tag `v4.0.1`（`3c9ec1b6`）のソースを読んで確かめた（実行はしていない）。

## 結論（先に）

round 1 の Major 7 件は M7 の一部を除いて直った。`"%"` と表の換算はソースと合い、受け入れ条件 2 も正しい規則を
テストする。セクション、`load` 後の presentation 設定、base の照合、作成時刻も決まった。新たに 1 件 Major がある。
M7 の修正で入った「デモの前置きに `createMasterSlides`（M2 の `defineSlideMaster`）を必ず使い、拒否はモジュールの
全スライドの不合格」という規則と、受け入れ条件 5 が両立しない。このままでは M2 が入るまで M1 を完了できない。
converged: no（Major 1）。

## 前ラウンドの解消状況

- M1 解消: option 表・§2・条件 2 が「`addSlide` 時に取り込んだレイアウト」（`defineSlideMaster` は定義時）に直った。
  ソース（`src/pptxgen.ts:679, 750`、`src/slide.ts:63`、`src/gen-xml.ts:136-139`）と一致する。
- M2 解消: 100 の規則の後に結果へ 20 の判定、既定幅は inch の floor（`src/gen-objects.ts:826-910`）。条件 2 の
  `x: 50`、`x: 150`、`w` 省略、極小値のケースはどれもソースどおりの結果を期待している。
- M3 解消: §4b で「新しいスライドは最後のセクションにしか入らない」として不変条件を保ち、それ以外は拒否する。
  上流の不整合は known difference と golden に回した。先頭スライドがセクションに入らない場合は m2 を参照。
- M4 解消: `load` 後は代入されたものだけを plan に入れる。サイズが異なる `layout` と `theme` は拒否し、Q7 に記録した。
  7(c) で docProps と theme の不変も確かめる。
- M5 解消: `load` でバイト列をコピーし、SHA-256 の指紋を照合する。レイアウト（名前と part）・セクション・プレースホルダ・
  `link.slide` を base に対して解き直し、条件 3 に拒否テストを足した。
- M6 解消: plan の `created` を `NewOptions.created` に渡す。条件 11 で wasm32 から `SystemTime::now()` に到達しないことを示す。
- M7 一部未解消: スライドの対応付け（id）、分母、known differences（`DEFAULT`/`Blank`、SVG フォールバック）、
  golden の扱いは直った。ただし前置きの規則が新しい問題を生んだ（M1 参照）。
- m1 解消（§6。ただし m3 参照）。m2 解消（`{type, idx}` 形と、名前が複数一致したときの拒否）。
  m3 解消（`AMBIGUOUS` と `layoutPart`）。m4 解消（§3・§6 に逸脱と理由を記載）。m5 解消（生成ケース）。m6 解消（§1）。
  nit1 解消（m5 参照）。

## Findings

### M1（Major）: デモの前置きと受け入れ条件 5 が両立せず、M1 が M2 なしでは完了しない
- 根拠: § "Running a demo" の **Setup** は、どのモジュールでも `execGenSlidesFuncs` の手順どおり
  `createMasterSlides(pptx)`（`defineSlideMaster` = M2）を呼ぶ。そして「M2 より前は拒否されるので、モジュールの全スライドが
  `setup needs M2` で不合格」とする。**Matching** は presentation レベルの拒否（setup）で「モジュールの全スライドを不合格」にする。
  一方 **Score** の「M1 のスライド」は、そのスライド id に記録された API とオプションがすべて M1 のもの。setup の
  `defineSlideMaster` はスライド id に属さないので、`demo_text`（6 枚）、`demo_shape`（2 枚）、`demo_image`（5 枚）の
  スライドは M1 に分類され、しかも必ず不合格になる。条件 5（「M1 に分類された全スライドが合格して M1 完了」）は、
  M2 の `defineSlideMaster` が入るまで満たせない。逆に setup の API を各スライドの記録に含めると、M1 に分類される
  デモのスライドは 0 枚になり、M1 の根拠は生成ケースだけになる。どちらと読むかで結果が変わり、自律ループで判定できない。
  なお M1 の 3 モジュールは `masterName` を使わない（`demo_text`/`demo_shape`/`demo_image` に `masterName` は 0 件）ので、
  `createMasterSlides` を抜いても両ライブラリの出力の意味は変わらない。
- 修正案: setup をマイルストーンごとに固定する。M1 では「docProps 代入と `LAYOUT_WIDE`。`createMasterSlides` は
  `masterName` を使わないモジュールでは両ライブラリとも呼ばない」とし、M2 以降は完全な前置きを使う。
  あわせて「setup の API はそのモジュールの全スライドの記録に含める」と明記し、分類が一意に決まるようにする。

### m1（Minor）: 「拒否は理由を問わず不合格」と golden の「拒否で合格」が矛盾する
- 根拠: **Score** は「a refusal is a failure, whatever its reason」、**Upstream-defect slides** は「§4b が要求する拒否が
  起きたら合格（golden がそれを記録）」。条件 5 も「Refusals count as failures」。
- 修正案: Score に「golden が拒否を期待するスライドは除く」と例外を書く。

### m2（Minor）: 最初のセクションより前のスライドの扱いが §4b に無い
- 根拠: 白紙で `addSlide(); addSection({title:'A'}); addSlide({sectionTitle:'A'})` とすると、上流は 1 枚目をどのセクションにも
  入れない（`src/pptxgen.ts:693-710` は 1 枚目の時点でセクションが無いので何もしない）。そのため `sectionLst` の連結が
  `p:sldIdLst` と一致しない。読み込んだセクション無しのデッキに `addSection` した場合も、既存スライドが同じ状態になる。
  #680 の `add_section(name, at_slide > 0)` は先頭を `"Default Section"` に入れるので、実装は不変条件を保てる。ただし
  上流のダンプとセクション一覧が食い違い、known-differences にも §4b にも書かれていない。M1 のデモはどれも先に
  `addSection` を呼ぶので、今のところ表面化しない。
- 修正案: §4b に「先頭のセクション無しスライドは `Default Section` に入る（#680）」と書き、上流との差を known difference にする。

### m3（Minor）: 保存ごとの圧縮方式の選択が Rust の前提条件の表に無い
- 根拠: §6 は「保存ごとに圧縮方式を選ぶのは Rust の前提条件」とするが、Milestones の M1 の前提（G1…G7）にも #676 にも無い。
- 修正案: M1 の前提に加えるか、#676 に子項目を立てる。

### m4（Minor）: `load` → `write` での `dcterms:modified` の扱いがあいまい
- 根拠: §1 は「同じ時刻を、#683 が core properties を書くところの `dcterms:modified` に使う」とする。§4 は「core.xml は
  代入されたものだけ」、7(c) は「core/app properties は不変」。何も代入していない `load` → `write` で `modified` を
  更新するかどうかが読み取れない。更新するなら 7(c) が落ちる。
- 修正案: 「`load` 後は、何かを代入したときだけ `modified` を更新する」か「常に更新しない」のどちらかを書く。

### m5（Minor）: SVG の外部参照の検査が `href` だけ
- 根拠: §2 は `href`/`xlink:href` を拒否するが、`style` 属性や `<style>` 内の `url(http…)`・`@import` も
  ビューアに取得させうる。
- 修正案: `url(` と `@import` を含む `style` を、`#fragment` 以外なら拒否すると書き足す（または `<style>` 要素を拒否する）。

### nit1: §2 の表が崩れている
- 296 行目で表の最終行（`link.slide`）に続けて「Then it applies the plan …」が同じ行にあり、Markdown の表の一部として
  描画される。段落を分ける。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 5 / nit 1）
