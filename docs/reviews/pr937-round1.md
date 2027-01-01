# PR #937 レビュー（Opus, round 1）

対象: loop-du9 @ db475246daffad1c66045510300013ea083e91ce

## 結論（先に）
PR 単体の挙動は upstream docx 9.21.0 とよく合っている。節ごとの sectPr、最後の節を body の sectPr にすること、
ヘッダー/フッターの default/first/even、settings の evenAndOddHeaders、PAGE/NUMPAGES/SECTIONPAGES の
フィールド構造を確かめた。rId の重複やぶら下がりも無い。
ただし、この PR は du4/du5/du6/du10/du12 を含まない古い main（a80a6f8b）の上にあり、今の main とは 13 ファイルすべてで衝突している。
衝突は文面だけでなく型の設計にも及ぶ。du10 の `Inline::Field`、du12 の `Settings`、du6 の `LevelFormat`（`docx::NumberFormat` の mirror）が
この PR の同名・同義の定義とぶつかる。main を取り込んで統合しないとマージできないので、**converged: no**。
取り込み後の round 2 では、下の M1 に挙げた統合点を見る。

## 前ラウンドの解消状況
（round 1 のため無し）

## upstream との照合（問題なし）
- 節の sectPr: `type`（その節の始まり方として節 i の sectPr に入る）、pgSz/orient、pgMar 7 値、pgNumType start/fmt、cols、
  titlePg（定義されたときだけ）。プローブで 3 節（continuous / 未指定 / evenPage）を書いた。start と titlePg は次の節に漏れない。
  未指定の節は `w:type="nextPage"`（`insert_section_break` 由来）で、upstream は type を省く。意味は同じ。
- 最後の節は `w:body/w:sectPr` で、それ以外は節の最後の段落の pPr に入る。upstream は `body.ts:126-143` の `lastParagraphOfSection` で同じことをする。
  空の節には空段落を足す（upstream の `createSectionParagraph` と同じ）。
- ヘッダー/フッター: 指定した種類ごとに part を作り、`headerReference`/`footerReference` を節順に書く。
  first を指定しても titlePg は自動で付かない（upstream `section-properties.ts:334-336` と同じ）。
  `evenAndOddHeaderAndFooters` は `w:evenAndOddHeaders`（false なら `w:val="false"`）になる。upstream は常に書く（`file.ts:277`）が、
  この PR は指定されたときだけ書く。省略時の意味は同じ。
- PageNumber: begin / instrText（` PAGE ` ` NUMPAGES ` ` SECTIONPAGES `）/ separate / end を、それぞれ別の run に TextRun の rPr 付きで書く
  （`run.ts:141-154,220-237` と同じ分け方）。差はキャッシュの結果 `<w:t>1</w:t>` と、空になった anchor run `<w:r/>` が 1 つ残ること。ADR note に記載がある。
- rId: 3 節に 4 個の story を書くプローブで rId8〜rId11 が一意になり、全部が rels と Content_Types で解決した。
  ヘッダー付きの base を読み込み 2 節にしたプローブも確かめた。節の分割で参照がコピーされ（同じ rId を 2 つの sectPr が指す）、
  add_header はその節の参照だけを付け替える。ぶら下がりは無い。
- Err ⇒ 無出力: `build_with` はすべてメモリ上の `Document` で進み、`to_bytes` は最後の 1 回だけ。Packer の拒否 6 種を JS から確かめ、
  どれも例外で、出力は無かった。

## 検証（手元）
- `cargo test -p ooxml-docx-wasm --all-features`: 3 + 23 passed。
- `tools/heavy.sh bash packages/docx/build.sh` と `node --test packages/docx/test/docxjs-*.test.mjs`: 32 passed
  （python-docx 1.2.0 で e2e 2 件が実際に走った）。
- 手書きの変異:
  - 殺された:
    - JS で settings を落とす（e2e と model）
    - JS で first と even を入れ替える（e2e と model）
    - JS で titlePage を落とす（e2e と model）
    - JS で start を落とす（model と e2e）
    - Rust の `write_fields` を逆順でなくする（`section_stories_and_fields`）
    - Rust で First と Even の HeaderFooterType を入れ替える（e2e で落ち、Rust テストは通る）
  - 生き残った: m3 を参照。
  - Rust で `format_section` を節 0 だけにする変異は Rust テストを通る。e2e の LANDSCAPE で落ちるはずだが、wasm の再ビルドは省いた。

## Findings

### M1（Major）: main と 13 ファイルで衝突し、du10・du12・du6 と型の設計が重なる。取り込んで統合しないとマージできない
- 根拠: `git merge-tree --write-tree origin/main(d1da5adb) HEAD` が次の 13 ファイルで CONFLICT を出す。
  plan.schema.json, doc.rs, plan.rs, tests/plan.rs, ADR-0038, docxjs-option-contracts.mjs, docxjs.d.ts, contract.mjs, index.mjs, normalize.mjs,
  docxjs-e2e.test.mjs, docxjs-model.test.mjs, docxjs-readback.py。文面以外の衝突は次の 6 つ。
  1. main（du10）にはすでに `Inline::Field { field: String, bookmark, hyperlink, identifier }` がある（pageRef/seq）。
     そのコメントには「page と numPages は headers/footers の unit」とある。この PR は別の `Inline::Field { field: PageField, r_pr }` を足す。
     1 つの `kind: "field"` に統合する必要がある（`field` は pageRef/seq/page/numPages/sectionPages、`rPr` は page 系だけ）。
     書き込み経路も 1 つにする。main の `Later` / `apply_items` と、この PR の `pending` / `write_fields` が並ぶ。
  2. main（du12）の `Settings { update_fields }` と、この PR の `Settings { even_and_odd_headers }` を 1 つの struct にまとめる。
     main の「G11 の setting は編集より前に書く」という順序も保つ。
  3. main（du6）の `mirror!(LevelFormat => docx::NumberFormat { … })` と、この PR の `mirror!(NumberFormat => docx::NumberFormat { … })` が同じ写像を二重に持つ。
     JS 側の `ENUMS.LevelFormat` と `ENUMS.NumberFormat` もそう（upstream では別の export だが、値の表は 1 つにできる）。
  4. main の doc.rs は節 0 だけを前提にしている（`prepare(&plan)`、`set_lists(&mut prepared, section, …)`、styles、TOC、hyperlink/bookmark）。
     この PR の `prepare(blocks, root)` は `Block::Paragraph` だけを受け、それを全節とヘッダー/フッターで使う。
     統合後は、節 1 以降とヘッダー/フッターの story でも次を確かめる。numbering（du6）、TOC（du12）、hyperlink/bookmark/field（du10）が正しく書かれるか、
     書けないものはその plan path で拒否されるか。とくにヘッダー内の外部 hyperlink は、関係を header part に置く必要がある。
  5. 節 0 の pending フィールドの ParaRef は、batch の `first + i` で決まる。main の numbering 付き batch（`NewParagraph.list`）と合わせたときも、索引がずれないこと。
  6. この PR の section-ending のテスト（`page_at_section_end_matches_single_append`）を、main の `batch_matches_one_by_one` の範囲に入れる。
- 修正案: Codex が main を取り込み（merge、rebase しない）、上の 1〜6 を統合する。各点のテストを付け、マージコミットのメッセージに解き方を書く。round 2 で再レビューする。

### m1（Minor）: 契約内のキーの値なのに、構築時ではなく Packer 時に Rust のエラーで拒否されるものがある（受け入れ条件 4）
- 根拠: JS から次の 4 つを試した。どれもコンストラクタを通り、`Packer.toBuffer` が Rust の plan エラーを投げる。
  - `column: { count: 2, equalWidth: false }`（children 無し）→ `InvalidPlan /sections/0/columns/children`
  - `column: { count: 3, children: [2 本] }` → 同上
  - `column: { count: 0 }` → `ValueOutOfRange /sections/0/columns/count`
  - `pageNumbers: { start: -1 }` → `ValueOutOfRange …/start`

  upstream はどれも書く（`columns.ts:78-88`、`page-number.ts:95-100`）。
- 修正案: JS で G4 と同じ条件（不等幅なら幅の本数 = count で 45 以下、count >= 1、start >= 0）を構築時に検査する。
  `UNSUPPORTED_OPTION`（または `INVALID_VALUE`）とオプションのパスで拒否し、既知の差に載せる。

### m2（Minor）: upstream と段落の数が違う 2 つの場合が、既知の差に載っていない
- 根拠:
  - (a) 複数の節があり、最後の節が空のとき。この PR は空段落を 1 つ足す（e2e の 2 件目が `['1', '']` を期待している）。
    upstream は足さず、body の sectPr だけを書く（`body.ts:159-162`）。`insert_section_break` は後半に段落が要る（AlreadySectionEnd）ので、この差は避けられない。
  - (b) 同じ `Paragraph` を節の境目で使い回したとき。upstream は `Body.push`（`body.ts:191-204`）と `lastParagraphOfSection` の
    `indexOf` の条件で、sectPr 用の空段落を別に足す。plan はコピーなので、この PR は足さない。
- 修正案: ADR-0038 の du9 note の「Known differences」に (a)(b) を足す。(b) は JS で再現できる（同じ record が節の最後と次の節に出たら空段落を足す）ので、
  再現するか差として残すかを note に書く。

### m3（Minor）: Rust のテストが numPages と sectionPages の取り違えを検出しない
- 根拠: `mirror!(PageField …)` を `SectionPages = "numPages", NumPages = "sectionPages"` に変えても、`cargo test -p ooxml-docx-wasm` は全部通る
  （schema の順も変わらない）。理由は 2 つ。`section_stories_and_fields` はヘッダーに 3 つの命令があることしか見ない。
  e2e はキャッシュがすべて `1` なので区別できない。
- 修正案: 本文の段落で `inlines` の順に ` PAGE ` → ` NUMPAGES ` → ` SECTIONPAGES ` が出ることを、位置で確かめる。

### m4（Minor）: `evenAndOddHeaderAndFooters` に boolean 以外を渡すと拒否する。upstream は真偽値として受ける
- 根拠: upstream は `options.evenAndOddHeaderAndFooters ? true : false`（`file.ts:277`）。この PR は `null` と `1` を `INVALID_VALUE` で拒否する。
  du1〜3 の m4 では、upstream が JS の型変換で受ける値を受ける方針だった（`creator: null` など）。
- 修正案: truthy で受ける（`null` と `undefined` は false）か、拒否を既知の差に書く。

### n1（nit）: `NumberFormat` の d.ts が `Readonly<Record<string, string>>` で、キーの綴りを間違えても型エラーにならない（loop の P3 と同じ）
- 修正案: `ENUMS` のほかの enum と同じく、キーをリテラルで並べる。

### 他の open PR との干渉（記録）
- #940（du7 表）、#941（du8 画像）、#938（du11 脚注）は、同じ plan.rs、doc.rs、normalize.mjs、schema に触れる。
- du7 と重なる点: 節が表で終わるとき、upstream は sectPr 用の空段落を足す（`body.ts:133-139`）。この PR の `ends` は `paragraph_count() - 1` を使うので、
  表の中の段落を指し、`insert_section_break` が `UnsupportedContext("w:tbl")` を返す。後から入る方で、空段落を足す経路とテストを付けること。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 4 / nit 1）
