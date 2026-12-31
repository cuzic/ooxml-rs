# PR #911 レビュー（Opus, round 1）

対象: loop-du5 @ 9d9d7ef4232ae139386116def3993cab4738b1ec

## 結論（先に）
優先順位（factory の既定 → `styles.default` の浅い上書き → paragraphStyles → characterStyles、同じ id は後勝ち）は
upstream 9.21.0（`src/file/file.ts:314-319`、`styles/styles.ts:139-155,163-204`、`styles/factory.ts`、`style/default-styles.ts`）と一致し、
規則 (b)、前方参照・相互 link、`Err` で出力なし、base ありの `UnsupportedInUnit` も挙動で確かめた。
ただし規則 (a) の名前比較が大文字小文字を無視しており、upstream（完全一致）と違う出力を `Ok` で黙って返す。
この差は ADR にも known-differences にも記録がないため Major とした。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ、すべて blank）
- factory の 31 スタイルは blank の id・name・属性と一致。`builtins()` の uiPriority/semiHidden/unhideWhenUsed/quickFormat/link は
  upstream のコンストラクタの spread 順と合う。`footnoteReference: { run }` で superscript が消える点も upstream と同じ。
- TOC の字下げ: `document.run.size` が 24 なら TOC2–9 は `(n-1)*240` で replace。200 のままなら replace を出さない。
- 規則 (a): `title: { name: 'toc 1' }` → TOC1 を remove。explicit な `TOC2` が `name: 'toc 1'` → TOC1 を remove。
  paragraph の X（`toc 1`）を同じ id の character が上書き → TOC1 は残る。explicit な TOC1 が別名で X が `toc 1` → remove しない。
  いずれも upstream の `unique` → `otherNames` → `kept` と同じ結果。
- 規則 (b): Normal と DefaultParagraphFont を replace しても、3 つの `w:default` は残る（styles.xml を確認）。
- 前方参照: A（basedOn/next=B）を B より前に書く場合と、Entry↔Glyph の相互 link は `Ok`。循環（A↔B、Normal basedOn Heading1）は `StyleCycle`、
  存在しない参照は `UnknownStyle`、kind の違う next は `StyleTypeMismatch`。すべて Packer の `Err` で出力なし。
  名前の入れ替え（Title↔Heading1）は一時名の予約で `Ok`。
- DUPLICATE_STYLE_NAME: `a`/`A`、`Ä`/`ä`、`toc 1` を 2 つ → constructor で拒否。
- base あり + styles → `UnsupportedInUnit /styles`（Rust テストで確認済み）。
- 手書きの変異（コミットしない）:
  - JS で TOC の remove を外す → e2e とモデルの 2 件が落ちる。
  - `put` を先勝ちにする → e2e とモデルの 2 件が落ちる。
  - 自己 basedOn を残す → e2e と参照テストの 2 件が落ちる。
  - Rust で shell に basedOn/next/link を渡す（予約しない）→ `style_plan_resolves_forward_links_and_preserves_default_marks` が落ちる。
  - いずれのテストも変異を検出した。
- 手元: `bash packages/docx/build.sh` と `cargo test -p ooxml-docx-wasm --all-features` が緑。
  `node --test packages/docx/test/docxjs-*.test.mjs`（python-docx は venv）も 33 pass。

## Findings
### M1（Major）: 規則 (a) が `toc N` を大文字小文字を無視して比べ、upstream と違う出力を黙って返す
- 根拠: `normalize.mjs:386` が `/^toc ([1-9])$/i` を使い、Rust の remove 検査（`doc.rs:212` の `eq_ignore_ascii_case`）もこれに合わせている。
  upstream は `styles.ts:188-191` で `otherNames.has(styleNameOf(child))` を使い、名前を完全一致で比べる。
  プローブ: `paragraphStyles: [{ id: 'Entry', name: 'TOC 2' }]` で、upstream は TOC2（`toc 2`）と Entry（`TOC 2`）の両方を書く。
  この PR は TOC2 を消した styles.xml を `Ok` で返す。
  さらに `new Paragraph({ style: 'TOC2' })` を足すと、upstream では通る文書が Packer の `UnknownStyle` になる。
  `docxjs-model.test.mjs:349,364` がこの差をそのまま期待値にしている。ADR の du5 note と known-differences.json には記録がない。
- 修正案: 次のどちらかにする。
  - 完全一致に戻す（`/^toc ([1-9])$/`、Rust 側は `==`）。この場合 `TOC 2` は既知の DUPLICATE_STYLE_NAME で拒否される。
  - 大文字小文字を無視する比較を残すなら、理由（G7 と Word が名前を大文字小文字なしで比べる）を ADR の du5 note と
    known-differences.json に書き、upstream との差として扱う。

### m1（Minor）: 同じ TOC を 2 回 remove すると `InvalidPlan` ではなく `UnknownStyle` になる
- 根拠: `doc.rs:215` の `ids.insert(id)` が戻り値を見ていない。`remove: ["TOC1","TOC1"]`（置き換えのスタイルあり）では、
  2 回目の `remove_style` が `UnknownStyle` を返す。ADR の du5 note は「repeated operations return InvalidPlan」と書いている。
  codex の P2 指摘と同じ内容。拒否なので出力は出ない。
- 修正案: `if !ids.insert(id) { return Err(InvalidPlan …) }` にし、テストを 1 件足す。

### m2（Minor）: `name: ''` が「name なし」として扱われず、Packer で `InvalidValue` になる
- 根拠: upstream は `style.ts:171` の `if (options.name)` で空文字の name を書かない（name を省略したのと同じ）。
  この PR は `entry.name === undefined` のときだけ id で補うので、`''` がそのまま Rust に渡り、
  `InvalidValue /styles/add/0 invalid style name: ""` で拒否される。安全側の拒否。
- 修正案: `if (!entry.name) entry.name = id;` にする。

### m3（Minor・干渉）: #917（du12 TableOfContents）と #913（du6）が同じファイルに触れている
- 根拠: 両 PR とも normalize.mjs、contract.mjs、plan.rs、doc.rs を変える。du12 の TOC 項目が `TOCN` を pStyle に使う場合、
  この PR の規則 (a) で TOCN が消えると `UnknownStyle` になる。
- 修正案: 後からマージする方で、規則 (a) と TOC 項目の組み合わせのテストを 1 件足す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
