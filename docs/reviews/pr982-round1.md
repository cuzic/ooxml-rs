# PR #982 レビュー（Opus, round 1）

対象: impl/pptxgenjs-auto-paged-slides @ 1c0fea90a1adbf96c7c88101951dd2abcad1a586
（レビュー中に main の取り込み 2522d891 が入った。衝突は無く、`run-demo.mjs` の分岐も残っている。2522d891 で model 184 pass、harness 13 pass、scoreboard `--check` 通過を確かめた）

## 結論（先に）
`newAutoPagedSlides` は pptxgenjs@4.0.1 と同じ意味で動く。複数の addTable、既存の後続スライドへの流れ込み、
1 ページに収まる場合、autoPage なし、拒否のあと、返したスライドへの addText と autoPage の全てで、
配列の中身・同一性・出力スライドへの記録先が上流と一致した。fail closed、ハーネス、一度だけ正規化する設計も崩れていない。
converged: yes（Blocker/Major 0）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確かめたこと

### 1. 上流との一致（両ライブラリで同じスクリプトを実行）
wasm をビルドし、pptxgenjs@4.0.1 と `@ooxml-rs/pptx/pptxgenjs` で同じ呼び出しを実行した。
返されたオブジェクトに通し番号を振って同一性を比べ、返したスライドに `addText('MARK-…')` を置いて、出力のどの slideN.xml に入るかを見た。
結果は、次の全行で両者が一致した（代入時の例外の種類だけが違う。後述）。

- 最初の addTable の前: `undefined`
- 10 行の autoPage を 2 回: どちらも、同じ 2 枚のスライドを同じ順で返す。配列は呼ぶたびに作り直され、getter は毎回同じ配列を返す。ページ側のスライドは `[]`
- 1 ページに収まる場合と autoPage なし: `[]`
- 拒否（`addTable([])`、`addTable(['x'])`）: 両者とも例外になり、直前の配列（同一オブジェクト）のまま
- 既存の後続スライドへの流れ込み: `b` の表が `c`（自分の autoPage 済み）と、`c` が作った続きのスライドに流れ込む。`b` の配列は `[c, c の続き]`、`c` の配列は `[]` に上書きされる
- 返したページスライド自身の autoPage: 末尾を越えて新しいスライドを作り、正しい 2 枚を返す
- 全 8 枚のスライドについて、表の数と MARK の位置が一致した

### 2. fail closed
- 呼び出し時の拒否（INVALID_VALUE、上流でも例外になる空配列・不正な行）で値は変わらない。
- `sectionOf` による遅い拒否（loaded deck で `Default-N` が衝突する §4b のケース）も、
  `addTables` の先頭、publish の前で起きる。プローブで、`undefined` と `[]` のどちらも保たれることを確かめた。
- 代入を `UNSUPPORTED_API` で拒否するのは妥当。上流は getter だけなので、strict mode の ES module では代入が `TypeError` になる。
  facade の既存の規則（setter の無いプロパティへの代入は拒否）と同じ。

### 3. run-demo.mjs
- 新しい分岐は `newAutoPagedSlides` だけに効く。配列なら各要素を表のスライドの record で包み（両ライブラリ同じ）、配列以外はそのまま返す。
- 配列以外が返るのは次の 3 つ。(a) addTable 前の `undefined`: 両者同じく、`.forEach` で例外として記録される。
  (b) 読み取りの拒否: catch 側で refusal が記録される。(c) 拒否された addSlide の代わりの inert: そのスライドはすでに「setup refused」で比較されない。
  どれも、上流で例外になる呼び出しを黙って通すことにはならない。
  (c) では ours 側の forEach のコールバックが走らず、続きのスライドへの呼び出しの特徴量が記録されない。ただし比較の対象外なので、判定には影響しない。
- 変異: この 1 行を外すと、demo_table のテストが落ちることを確かめた。

### 4. 一度だけ正規化する設計
`auto-page.mjs` と `tablePages` は変わっていない。ページは 1 回の `tablePages` の結果から配られ、`index.mjs` はスライドごとのビュー（`views[i]`）を持つだけ。
`slides` に入るのは addSlide と autoPage で足したスライドだけなので（`slides.push` は 2 か所）、`views` と `slides` の添字はずれない。
新しいスライドのビューは、プレースホルダーの `used` を自分で持つ。

### 5. #948 nit1 を既知の差に回した判断
妥当。上流の表は `<a:tblPr/>` で、表スタイルが無い。黒が付かない run は tx1（既定テーマの dk1 = windowText 000000）になるので、既定テーマでは見た目は同じ。
dk1 が黒でないテーマでは色が変わる。ただし、上流自身もリンクのあるページには黒を付けないので、同じ性質の差が 1 つ増えるだけ。挙動を合わせるには、数値 run を上流どおり落とす必要があり、既知の差の 1 つ目を覆すことになる。
Issue の owner コメント（note に 1 行足す）とも合っている。

### 手元で回したもの
- `node --test test/pptxgenjs-model.test.mjs`: 182 pass
- `PYTHON=… node --test test/pptxgenjs/harness.test.mjs`: 8 pass（新しい dump 比較を含む）
- `node test/pptxgenjs/scoreboard.mjs --check`: 通過（M1 10/10、all 10/81）
- 変異: ページ側の `[]` を消す → model の 2 件が落ちる。run-demo の分岐を消す → demo_table が落ちる。

### 他の open PR との干渉
`index.mjs`、`run-demo.mjs`、ADR-0037、`pptxgenjs.d.ts` に触れる open PR は無い（#983 は docx の scoreboard だけ）。

## Findings

### m1（Minor）: `sectionOf` による拒否で値が変わらないことのテストが無い
- 根拠: 新しいテストが確かめる拒否は `autoPageHeaderRows: -1`（INVALID_VALUE、`tablePages` の中）だけ。
  `addTables` の中の `sectionOf` 拒否（model test 3072 行目のケース）で `newAutoPagedSlides` が保たれることは、テストで固定されていない。
  今の挙動は正しい（プローブで確認）。ただし、`autoPaged.set` を `sectionOf` の前に移す変異は、テストでは落ちない。
- 修正案: 3072 行目のテストの拒否のあとに、`assert.equal(slide.newAutoPagedSlides, undefined)` を 1 行足す。follow-up でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
