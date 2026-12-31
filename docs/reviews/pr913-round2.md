# PR #913 レビュー（Opus, round 2）

対象: loop-du6 @ 3442083ed4923a238ee46b8f1572d8e1e32aab66

## 結論（先に）
round 1 の Major 2 件と Minor 4 件、nit 1 件、du5 との干渉は、すべて挙動で直っていることを確かめた。
番号付き段落は dg15 の一括追加（`NewParagraph.list`）で書かれ、ビルドは線形になった。
main の取り込み（47dc090f）では、du4・du5・du12・dg15 の変更は落ちていない。
新しい Blocker と Major は無い。M2 の代わりのテストのうち、位置を確かめる assert は空振りしている（m1）。
converged: yes。ただし、現在の main（#931 du10）と 3 ファイルで衝突しているので CI が走っていない。マージの前に main を取り込むこと。

## 前ラウンドの解消状況
- M1: 解消。release の wasm を Node で計測した。番号付き段落 3000 件で 303 ms、通常の段落 3000 件で 71 ms。instance を 50 個に分けた場合は 3000 件で 264〜374 ms、12000 件で 1052〜1113 ms で、線形に伸びる（負荷平均 9.5 前後）。
  `numbered_build_walks_the_story_a_constant_number_of_times` は、段落 10 件と 1000 件で story の走査回数が同じであることを確かめる。round 1 の二次の経路を戻すと落ちる。
  `work-counter` は `ooxml-docx-wasm` の dev-dependency でだけ有効になる。`cargo tree -e features,normal --target wasm32-unknown-unknown` では出てこないので、`build.sh` の release の wasm には入らない（resolver 3）。
  有効にしたときの変化は、thread_local のカウンタと `#[doc(hidden)] pub fn reindex_count` だけで、挙動は変わらない。`--all-features` の workspace ビルドで有効になっても害は無い。
- M2: 解消（テストの一部に穴。m1 を参照）。`numbering_on_a_loaded_base_uses_fresh_ids_and_touches_only_new_paragraphs` は、R9（読み込んだ base で blank の再利用を許す）を入れると落ちる。
  round 1 の R10（`first + i`）は、numPr を一括追加の中で段落ごとに書くようになったので、コードとしてはもう無い。代わりの変異として、one-by-one の経路で `apply_list` を段落 0 に向けた（X1）。これは、batch と one-by-one のバイト一致の assert で落ちる。
- m1: 解消。bullet の段落が無くても、`numbering: { reference: 'default-bullet-numbering' }` は Ok になる（プローブ）。
- m2: 解消。`numbering: false` も、`reference` にオブジェクトを渡す形も `UNSUPPORTED_OPTION` になる（プローブ）。
- m3: 解消。R7（参照名の条件を外す）と R8（上書きの条件を外す）は、`blank_bullet_is_reused_only_for_its_name_and_overrides` で落ちる。
- m4: 解消。ADR-0038 du6 の note に、レベル 9 の拒否、一括追加の経路、`numbering: false`、スタイルでの拒否、予約名の明示参照が書かれている。
- n1: 解消（テストを追加）。
- du5 との干渉: 解消。`styles.paragraph` の filter から `numbering` と `bullet` を除いた。`paragraphStyles[].numbering`、`.bullet`、`.paragraph.numbering`、`default.document.paragraph.numbering` は、どれも `UNSUPPORTED_OPTION` になる（プローブ）。

## main の取り込み（47dc090f、`git show --remerge-diff`）
- `doc.rs`: マージの時点では、番号付けの処理を一括追加の後、TOC の挿入の前に置き、TOC のブロックを飛ばす。その後、631afe80 で `set_lists` に置き換えた。
  `set_lists` は、`write_numbering` の後で、段落を書く前に走る。`prepared.paragraphs` は、TOC を除いた Paragraph ブロックの順に並ぶ。`set_lists` は、同じ filter をかけたブロックと zip するので、順番がずれない。
  numPr は段落を書くときに一緒に書かれる。TOC の挿入は、そのあとで `paragraph_count` から位置を決めるので、番号付けの影響を受けない。順番は正しい。
- `plan.rs`: `LATER_FIELDS` は両側の和で、du6 の `abstractNums`、`nums`、`numbering` と、main の `styles`、`tabs` が抜けている。`STRING_FIELDS` と `ARRAY_FIELDS` も和になっている。
- JS: `contract.mjs`、`normalize.mjs`、`index.mjs`、`d.ts`、テストは、どれも和になっている。main の `base` を持つ `toPlan` に `...lists` が足され、du4 の bCs/szCs の期待値も反映されている。
  du4、du5、du10 以前の main、du12、dg15 から落ちたものは無い。生成物の `plan.schema.json` と `docxjs-option-contracts.mjs` は再生成されている（`gen-contracts --check` rc=0）。

## Findings

### m1（Minor）: M2 のテストで、numPr が追加した段落にあることを確かめる assert が空振りしている
- 根拠: `doc.rs` のテスト `numbering_on_a_loaded_base_…` の `body[p_start..].contains("n0")` は、numPr を含む `<w:p>` から本文の**末尾まで**を見る。numPr が base の段落 b0 にあっても、その後ろに n0 があるので通る。
  変異 X1b で確かめた。one-by-one の経路で `apply_list` を段落 0 に向け、`assert_eq!(a, b)` を外すと、このテストは通る。落ちたのは、別の理由の `numbered_build_walks_…` だけだった。
  今は batch とのバイト一致だけが、この変異を捕まえている。batch で書けない base（本文に alternate content がある、本文の末尾に section break がある）では one-by-one の経路しか走らないので、この位置の検査が効かない。
- 修正案: numPr を含む `<w:p …>…</w:p>` だけを切り出し、それが `n0` を含み、`b0` と `b1` を含まないことを assert する。

### n1（nit）: `reindex_count` を crate の root に置いている（ADR-0040 は `test_support` モジュール）
- 根拠: `lib.rs` の `pub use document::reindex_count`。`#[doc(hidden)]` で、feature を有効にするのは dev-dependency だけなので、実害は無い。
  ADR-0040 D3 は、テスト用の公開物を `#[doc(hidden)] pub mod test_support` にまとめている。
- 修正案: 次に触るとき、`test_support` モジュールに移す。急がない。

## 変異（手書き、コミットしない）
- 落ちた: X1（one-by-one で段落 0 に番号を付ける）、R9（読み込んだ base での再利用）、R7、R8
- 生き残った: X1b（X1 から、batch とのバイト一致の assert を外したもの。m1）

## 他の PR・main との関係
- 現在の main（79f85cc1、#931 du10 を含む）と `git merge-tree` で衝突する。衝突するのは `crates/ooxml-docx-wasm/src/doc.rs`、`crates/ooxml-docx-wasm/src/plan.rs`、`packages/docx/src/docxjs/contract.mjs`。
  main の取り込みは Codex に渡す。
- `gh pr checks 913`: "no checks reported"。衝突のため CI が走っていない。

## 手元で回したもの
- `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2`: 緑
- `cargo clippy -p ooxml-docx -p ooxml-docx-wasm --all-targets --all-features -- -D warnings`: 緑。`-p ooxml-docx`（feature なし）も緑。
- `packages/docx/build.sh` の後に `node --test packages/docx/test/*.test.mjs`: 61 件すべて通過
- `gen-contracts.mjs --check`: rc=0

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）。マージは、main を取り込んで CI が緑になってから。
