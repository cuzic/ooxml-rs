# PR #917 レビュー（Opus, round 1）

対象: loop-du12 @ 27c962cdf4cad8366cd9e3d30b64036b662ab6cd

## 結論（先に）
フィールド構造（SDT・docPartGallery・begin/separate/end・`w:dirty="true"`・PAGEREF の dirty・settings 不変）と
16 スイッチの順序は upstream 9.21.0 の `field-instruction.ts` / `table-of-contents.ts` / `heading-entries.ts` と一致し、
契約外オプションの UNSUPPORTED_OPTION と Err ⇒ 無出力も成り立つ。ただし plan → `TocSwitches` の対応付けと
`tabLeader` を確かめるテストが無く、手書きの変異 3 つ（スイッチの取り違え・leader の取り違え）が Rust と Node の
全テストを素通りして誤ったフィールドコードを書く。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: スイッチの対応付けと tabLeader にテストが無く、取り違えが検出されない
- 根拠: `crates/ooxml-docx-wasm/src/plan.rs` の `Toc::spec` に次の変異を同時に入れ、`bash packages/docx/build.sh`
  後に `cargo test -p ooxml-docx-wasm --all-features` と `node --test packages/docx/test/docxjs-*.test.mjs` を回すと全部緑（30/30, 24/24）。
  1. `caption_label` ↔ `caption_label_including_numbers` を入れ替え
  2. `tc_field_level_range` に `page_numbers_entry_levels_range` の値を渡す
  3. `Leader::Hyphen` → `TabLeader::Dot`
  
  変異後の出力: `captionLabel:'Fig', pageNumbersEntryLevelsRange:'2-3', headingStyleRange:'1-3', tabLeader:'hyphen'` が
  `TOC \c "Fig" \l "2-3" \n "2-3" \o "1-3"` と `w:leader="dot"` になる（正しくは `TOC \a "Fig" \n "2-3" \o "1-3"` と `hyphen`）。
  e2e が確かめるのは `\h \o \t` だけで、model テストは JS の plan までしか見ない。
  JS 側でも `normalize.mjs` の `if (!value) delete switches[key];` を消す変異が生き残る（upstream は空文字のスイッチを
  書かないが、変異後は Rust の `quote` が空文字を拒否して Packer が落ちる）。
- 修正案: 16 スイッチすべてに別々の値を入れた TableOfContents を pack し、`instrText` を upstream の順で完全一致比較する
  e2e（または wasm の Rust テスト）を足す（期待値 `TOC \a "A" \b "Book" \c "C" \d "-" \f "F" \h \l "1-2" \n "2-3" \o "1-4" \p "/" \s "S" \t "X,2" \u \w \x \z`）。
  `tabLeader` は 5 値それぞれの `w:leader`、空文字スイッチは「省略される」ことを assert する。

### m1（Minor）: 複数の TOC で `_Toc` の採番が upstream と違う
- 根拠: `[TOC A {headingStyleRange:'2-2'}, TOC B {}, H1 'One', H2 'Two']` で、本 PR は Two=`_Toc1`, One=`_Toc2`。
  upstream（`heading-entries.ts:540-546`）は全 TOC の和集合を本文順に採番するので One=`_Toc1`, Two=`_Toc2`。
  リンク先は正しい（`covering_name` で再利用される）。ADR-0038 §1b は「upstream's naming」と書いている。
  G10 が 1 つずつ挿入する API のため wasm 側だけでは直せない（Codex review P2 と同じ）。
- 修正案: ADR note の known differences に記録する（G10 に複数 TOC の一括挿入を足すなら Open question に）。

### m2（Minor）: `cachedEntries: []` が空の TOC になる（upstream は見出しから埋める）
- 根拠: upstream は `hasCachedContent = cachedEntries.length > 0`（`table-of-contents.ts:147`）で、空配列は未指定と同じ。
  本 PR は `fill: "cached"` で空の TOC を書く（プローブで確認）。ADR note に差として書かれているが理由が無く、
  JS で空配列を未指定扱いにする 1 行で upstream と揃う。
- 修正案: `cachedEntries.length === 0` は `fromHeadings` にする（load では従来どおり `empty`）。差を残すなら理由を note に書く。

### m3（Minor）: 契約に載っているのに必ず Packer で落ちる値がある
- 根拠（いずれも Err で出力なしなので安全側）:
  - `beginDirty: false` → `StaleFieldRisk`。M1 では `settings.updateFields` を渡せないので成功する経路が無い
    （upstream は clean なフィールドを書く）。
  - `entryAndPageNumberSeparator: ' '` → `InvalidValue`（`quote` が空白だけの引数を拒否。upstream は `\p " "` を書く）。
    `"` や `\` を含む値も同じ。
  - `hyperlink` なしの `cachedEntries[].href: 'bad name'` → `InvalidValue`（upstream は hyperlink なしで href を読まない）。
  
  どれもコンストラクタではなく `Packer.toBuffer` の `DocxJSBuildError` になる（du-common「契約外は呼び出し時に拒否」、§2）。
- 修正案: JS で呼び出し時に `UNSUPPORTED_OPTION`/`INVALID_VALUE` にするか、known differences に列挙する。
  href の検査は `hyperlink` のときだけにする。

### m4（Minor）: テストの穴 2 つ
- `StyleLevel` の要素を `{ ...item }` で写すので、列挙不可の独自キーが UNSUPPORTED_OPTION を逃れる
  （プローブで受理を確認。Codex review P2 と同じ。upstream は読まないので挙動上の害は無い）。
- e2e の配置 assert `xml.lastIndexOf('First') > xml.indexOf(sdt)` は SDT 内のエントリ 'First' でも満たされる。
  `doc.rs` の `Place::Before` を `After` にする変異で Node は緑（Rust の `adjacent_trailing_tocs_keep_plan_order` が落ちるので全体では検出）。
- 修正案: `Reflect.ownKeys` で検査してから写す。e2e は SDT の後ろにある見出し段落（`_Toc` の bookmarkStart）の位置で比べる。

### du5（#911）との整合
- G10 は見出し用エントリのスタイルを名前 `toc N` で引き、upstream の `entryStyleOf`（名前優先、無ければ id `TOCN`）と一致する。
  #911 は `toc N` の名前を一意に保ち、styles をブロックより先に適用するので、両方が入っても順序は合う。
- 残る差: #911 で `TOCN` を別名で `replace` すると `toc N` という名前が無くなり、G10 は `UnknownStyle`、upstream は id `TOCN` に落ちる。
  両 PR のマージ後に styles + TOC の結合テストを follow-up で足すこと（本 PR の指摘には数えない）。

## 確認したこと
- スイッチの順序と引数の書き方（`\a \b \c \d \f \h \l \n \o \p \s \t \u \w \x \z`、`\t "name,level,..."`）は
  `field-instruction.ts:55-103` と同じ（`toc.rs` の `instruction`）。
- 範囲は `[1-9]-[1-9]` 昇順以外を JS で INVALID_VALUE、Rust で InvalidPlan（upstream より厳しい、安全側）。
- 契約外: `contentChildren`、`pageNumbers`、未知キー、未知の `tabLeader` は UNSUPPORTED_OPTION。
- blank の出力に `w:updateFields` は無い。TOC と PAGEREF の begin は `w:dirty="true"`、end は独立した段落。
- 手元: `cargo test -p ooxml-docx-wasm --all-features`、`bash packages/docx/build.sh && node --test packages/docx/test/docxjs-*.test.mjs`（python-docx の venv を PATH に置いて）すべて緑。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 4 / nit 0）
