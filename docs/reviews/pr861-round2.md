# PR #861 レビュー（Opus, round 2）

対象: loop-m1u13 @ ac22a531dc719f5cd8f17d72bc3f651e4a09ae95

## 結論（先に）
M1 は挙動で直った。セクションのある base では、新しいスライドを（join でも new でも）いったん最後の既存セクションへ移してから
`add_section` で分割するので、最後や途中の既存セクションが空でも、新しいセクションはすべての既存セクションの後ろに付く。
m2 は呼び出し時点の `AMBIGUOUS` になった。m1 は owner 側の判断で上流互換（最初の一致、最後でなければ拒否）に戻し、ADR note に
既知の過剰拒否として書いてある。main の取り込みで弱まったテストは無く、生成物は最新。新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。プローブ（コミットしない）で、`poi/bug65551.pptx`、`libreoffice/slide-sections.pptx` に空のセクションを途中と末尾に
  足した形（`Default(3), Mid(0), section-demo(4), Tail(0)`）、空のセクションが末尾に 2 つの形（`…, Tail(0), Tail2(0)`）の 3 つに、
  `sections: [F1, F2]`、スライド `new:0, new:0, new:1`（と、先頭に最後の既存セクションへの join を足したもの）を build した。
  6 通りすべてで、既存セクションの順と枚数は不変（join は最後の既存セクションに +1）、`F1(2), F2(1)` が末尾、`p:sldIdLst` と
  `p14:sldId` の連結が一致、新しい sldId は既存の最大より後、§4 の 4 つ以外の既存 part はバイト同一。
  変異（`joins_last` を元の `matches!(join, Join::Last)` に戻す）で `new_sections_follow_an_empty_last_section` が落ちる。
- m1: owner 判断どおり上流互換に戻した（`findIndex`、最後でなければ `SECTION_ORDER`、plan は変わらない）。ADR note とテスト 2 件が一致。
- m2: 解消。`slide.addText(…, { placeholder: 'Left' })` が呼び出し時に `AMBIGUOUS`（`normalize.mjs` の `placeholderOf`）。
  ガードを無効にする変異で `a name whose type selector is ambiguous is refused at the call` が落ちる。
- m3: 解消。#862 のマージ後に main を取り込み、互換表を再生成した。

## Findings
なし。

## 確認したこと（問題なし）
- main の取り込み（`git show --remerge-diff cbbde9ef`）: 手で解いた衝突は ADR-0037 の note の順だけ（main の unit 14 note を
  そのまま残し、unit 13 note を後ろへ）。main にあった `pptxgenjs-model.test.mjs` の `test()` 名は 1 つも消えていない。main から
  消えた行は schema キーの一覧 `section: { new: true }` が `{ new, existing, name }` に広がった 1 行だけ。
- 生成物: `node packages/pptx/test/generate-compat-table.mjs --check` は 0、`schema_file_matches_the_types`（plan.schema.json の
  `--check`）は ok。
- 手元: `cargo test -p ooxml-pptx-wasm --all-features` 全 ok。`node --test packages/pptx/test/pptxgenjs-model.test.mjs` は esbuild を
  スタブして 96 pass（esbuild の bundle テスト 1 件だけがスタブで落ちる）。e2e・python-pptx オラクル・clippy は CI（レビュー時点で実行中）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
