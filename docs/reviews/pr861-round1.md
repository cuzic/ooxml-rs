# PR #861 レビュー（Opus, round 1）

対象: loop-m1u13 @ 1c1838341a79b1fa70c471c617dbafb4497f636f

## 結論（先に）
既存デッキへの追記は、セクションの無い base と「最後のセクションが空でない」base では局所的で正しい。presentation.xml・rels・
[Content_Types].xml・app.xml の差分は追記分だけで、他の part はバイト同一、sldId・rId・cNvPr id・セクション guid も重ならない。
ただし、最後の既存セクションが空の base で新しいセクションを足すと、そのセクションが既存セクションの途中に差し込まれる（M1）。
JS の `addSlide()`（sectionTitle なし）が作る `Default-N` もこの経路を通るので、普通の呼び出しで起きる。converged: no。

## 前ラウンドの解消状況
- 初回。#803 round 1 の m2（セクションのある base での `section: null`）: 解消。Rust は `InvalidPlan` at
  `/slides/N/section` で拒否し（`existing_section_refusals`）、JS は §4b どおり新しい `Default-N` を作る。変異（ガードを無効化）で
  `existing_section_refusals` が落ちることを確認。

## Findings

### M1（Major）: 最後の既存セクションが空の base では、新しいセクションが既存セクションの途中に入る
- 根拠: `poi/bug65551.pptx`（10 セクション、スライドは "360º value" の 1 枚だけ、後ろの 7 セクションは空）に
  `sections: [{title:"Fresh"}]`、新しいスライド 1 枚 `section:{new:0}` の plan を build すると `Ok` で、結果のセクション順が
  `…, "360º value"(1), "Fresh"(1), "Value proposition"(0), …, "Appendix"(0)` になる。§4b は「`addSection` は既存のすべてのセクションの
  後ろに足す」と決めており、JS のモデル（`sections` の末尾に Fresh）とも食い違う。原因は `build` の適用順: `add_slide` は直前の
  スライドのセクション（"360º value"）に新しいスライドを入れ、`add_section(title, boundary)` はそのスライドを含むセクションを
  分割して直後に挿入する（`crates/ooxml-pptx/src/slides.rs` の `add_section`、`insert_by(|i, _| i == k + 1)`）。`joins_last` の
  スライドだけは `move_slide_to_section` で最後のセクションへ移すが、`Join::New` のスライドは移さない。
  JS では `PptxGenJS.load(bug65551)` → `addSlide()` で `Default-1` が作られ、同じ plan になる。不変条件（連結 = `p:sldIdLst`）は
  保たれるので Blocker ではないが、`Ok` で §4b と違う構造を黙って書く。
- 修正案: base にセクションがあるときは、新しいセクションに入るスライドも `add_slide` の直後に最後の既存セクションへ
  `move_slide_to_section` してから `add_section` で分割する（分割点がその最後のセクションの中になり、新しいセクションが末尾に付く）。
  `poi/bug65551.pptx` で「新しいセクションのみ（スライドあり）」と「join + new」の両方について、結果のセクション順を全体で比べるテストを足す
  （今の `join_an_empty_last_section` は join だけ、`join_last_existing_section_and_add_new_ones` は最後のセクションが空でない fixture だけ）。

### m1（Minor）: 既存セクションに同名が複数あると、最後のセクションへの `sectionTitle` が `SECTION_ORDER` になる
- 根拠: `sectionOf` は `findIndex`（最初の一致）で探す。既存セクションが `A, B, A` のデッキで `addSlide({ sectionTitle: 'A' })` は
  最後の `A` に入れるはずが `SECTION_ORDER`（JS のプローブで確認）。PowerPoint は同名セクションを許す。安全側の過剰拒否。
- 修正案: 一致が複数あるときは最後の一致を見る（`findLastIndex`）か、既知の差として ADR note に書く。

### m2（Minor）: 名前で選んだ placeholder が `{ type }` に変換され、write で `PlaceholderAmbiguous` になることがある
- 根拠: `placeholderOf` は名前が一意に一致すると、その placeholder の `{ type, idx }`（idx が無ければ `{ type }`）を plan に書く。
  idx の無い同じ type の placeholder が 2 つある layout では、呼び出しは通り、Rust で `PlaceholderAmbiguous`（`BUILD`）になる
  （JS のプローブで `{"type":"body"}` が出ることを確認）。§5 の「デッキが要るエラーも呼び出し時に」に反する。黙った誤りではない。
- 修正案: 変換した selector が layout の中で一意でなければ呼び出し時に `AMBIGUOUS` にする（JS で 1 行）。

### m3（Minor、マージ順）: #862（m1u14、互換表と plan schema の生成）と ADR-0037・`pptxgenjs-model.test.mjs`・契約が重なる
- 根拠: この PR は `pptxgenjs-option-contracts.mjs` に `pres.addSlide.loaded` と `slide.addText.placeholder` を足し、plan に
  `section.existing/name` を足す。#862 の生成表と schema（`plan.schema.json`、`--check`）は後からマージした側で再生成が要る。
- 修正案: 後にマージする PR で main を取り込み、生成物を再生成する。

## 確認したこと（問題なし）
- 局所性: `libreoffice/slide-sections.pptx`（3 master、join + new）、`project/powerpoint-mixed-deck-resaved.pptx`、
  `open-xml-sdk/animation.pptx`、`poi/bug65551.pptx` で、変わる part は §4 の一覧と新しい part だけ。presentation.xml の差分は
  `p:sldId` と `p14:sldId`/新しい `p14:section` の追加だけ、rels と content types は追記だけ、app.xml は Slides/Notes の数だけ。
  docProps/core.xml は props を代入したときだけ変わる。
- id: 新しい sldId（既存の最大より後）、rId、セクション guid、新しいスライド内の cNvPr id に重複なし。
- base の照合: plan の sha256 が違えば拒否（形式違いは `InvalidPlan /base/sha256`、`base: null` に bytes は `BaseMismatch`）。
  拒否テストは base が変わらないことを確かめている（`refuse`、`refusal_keeps_the_base`）。
- 複数 master: master 1・2 の layout で追記して Ok。`powerpoint_two_masters` は owner-inbox 4 の fixture 待ちで `#[ignore]`（仕様どおり）。
- main の取り込み（`git show --remerge-diff 1c183834`）: deck.rs は main の 2 パスのループを残して `joins_last` の移動を追加パスに入れた
  だけ。ADR は main の note を全部残して unit 13 を末尾へ移しただけ。model テストの schema は和集合。main にあった Rust の
  `#[test]` 名と JS の `test()` 名は 1 つも消えていない（`sections_on_load` は本体が §4b に合わせて変わったが、旧 `SectionsOnLoad`
  拒否が仕様で無くなったため）。
- 手書きの変異: null-on-sectioned ガードの無効化で `existing_section_refusals` が、新しいセクションの境界から `info.slide_count` を
  外すと `first_section_on_a_deck_without_sections` と `join_last_existing_section_and_add_new_ones` が落ちる。
- 手元: `cargo test -p ooxml-pptx-wasm --all-features` 全 ok。`node --test packages/pptx/test/pptxgenjs-model.test.mjs` は esbuild が
  無い環境なので esbuild をスタブして 94 pass（esbuild の bundle テスト 1 件だけがスタブで落ちる）。e2e と python-pptx オラクルは CI。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
