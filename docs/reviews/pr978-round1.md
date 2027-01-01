# PR #978 レビュー（Opus, round 1）

対象: loop-du13 @ ff1b81cf190de47ca4294ae67b20d7aeb46cd82a

## 結論（先に）
`Document.load` の骨格（書き込みゲート、節の追記、restart の扱い、スタイル解決、id、プロパティ、拒否で出力なし）は
ADR-0038 §4 どおりに動き、手元の Rust テスト（load 25 / plan 72）も緑。ただし、base の最後の本文段落のあとに
`w:altChunk` か本文直下の `mc:AlternateContent` がある文書では、節区切りがその手前の段落に入り、base の内容が
黙って追記側の節（改ページ後、追記側の用紙設定）へ移る（M1）。converged: no。
あわせて、最後の段落に複合フィールドや変更履歴付きの段落記号がある base が §4 に無いコードで丸ごと拒否される（m1）。
main と ADR の末尾で衝突しているため CI が 1 本も走っていない（m2）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: 最後の本文段落のあとに altChunk / mc:AlternateContent がある base で、base の内容が追記側の節に移る
- 根拠: `section_tail`（`crates/ooxml-docx-wasm/src/doc.rs`）は「最後の索引付き段落に `insert_section_break` できるか」だけで
  carrier の要否を決める。段落索引は `mc:AlternateContent` に降りず、`w:altChunk` は段落を持たないので、
  本文が `…<w:p>last</w:p><w:altChunk r:id=…/><w:sectPr>…` のとき `last` が「区切りを運べる段落」と判定される。
  プローブ（load.rs の `base()` で組んだ base + `plan_para("new")`）の出力:
  - altChunk: `<w:p><w:pPr><w:sectPr>…</w:sectPr></w:pPr><w:r><w:t>last</w:t></w:r></w:p><w:altChunk r:id="rId77"/><w:p>…new…</w:p><w:sectPr><w:type w:val="nextPage"/>…`
  - 本文直下の `mc:AlternateContent`（Choice/Fallback に段落）: 同じ形で、AlternateContent が base の節区切りより後ろに残る。
  どちらも `Ok`。base の最後の節に属していた内容が、追記した節（改ページ後・追記側の `page`/ヘッダー）に黙って入る。
  §4 rule 1「base の最後の節はその性質を保つ」と局所性の規則に反する。`insert_section_break` の拒否理由を聞く方式では、
  この形は「区切りを運べる」と答えが返るので検出できない（ADR note の「ooxml-docx に聞くのでずれない」の前提が崩れる）。
- 修正案: 最後の本文直下の段落と本文の `w:sectPr` の間に、段落以外の内容を持つ要素（`w:altChunk`、`mc:AlternateContent`、
  ほか `w:bookmarkEnd` のような範囲マーカー以外）があれば carrier にする。両方の形のテストを足し、ADR note の
  carrier の一覧を直す。

### m1（Minor）: 最後の段落に複合フィールド・変更履歴付きの段落記号・`w:pPrChange` がある base が、§4 に無いコードで拒否される
- 根拠: scratch 上の `insert_section_break` は `check_structure_neighbour` で最後の段落自体を調べ、`InsideField` /
  `InsideRevision` / `TrackedPropertyChange` を返す。`section_tail` はこれを carrier に振り替えず `/base` の拒否にする。
  プローブ: 最後の段落が `DATE` の複合フィールド → `InsideField at /base`、段落記号が `w:rPr/w:ins` → `InsideRevision at /base`、
  `w:pPrChange` → `TrackedPropertyChange at /base`。どれも carrier（空段落）なら区切りを置ける形で、`trackRevisions` が
  off の履歴付き文書や、末尾に日付・ページのフィールドを置いた文書は普通にある。§4 の拒否コードにも ADR note にも無く、
  JS の `buildError` の対応表にも無い。安全側なので Minor だが、この PR で直すのを勧める。
  なお本文の `w:sectPr` に `w:sectPrChange` がある場合（`TrackedPropertyChange`）は carrier でも実際の編集で拒否されるので、それは拒否のままでよい。
- 修正案: scratch の結果が `InsideField` / `InsideRevision` / `TrackedPropertyChange` のときも carrier にし、3 形のテストを足す。

### m2（Minor）: main と衝突しており CI が走っていない
- 根拠: `gh pr view 978` は `mergeStateStatus: DIRTY`、`gh pr checks 978` は「no checks reported」。衝突は
  `docs/adr/0038-docxjs-compatible-api.md` の末尾だけ（main の du14 の note）。手元で main を取り込んだ状態
  （ADR は両方を残す解消）で `bash packages/docx/build.sh` と `node --test packages/docx/test/docxjs/*.test.mjs`（12/12）は緑、
  `packages/docx/test/*.test.mjs` は python-docx の無い環境のため読み戻し系 30 件が `ModuleNotFoundError` で落ち、それ以外は緑。
- 修正案: main を取り込んで（ADR の note は両方残す）CI を緑にする。

### m3（Minor）: note の id のテストが無い
- 根拠: `numbering_and_note_ids_start_above_the_bases` は numbering しか調べていない。プローブでは base の脚注 `w:id="40"` の後に
  追記した脚注が `w:id="41"` になり、挙動は正しい。受け入れ基準の「ids」の項目と test 名に対して穴がある。
  画像の `wp:docPr/@id` を base の既存図形（本文・ヘッダー）と比べるテストも無い（このレビューでは未確認）。
- 修正案: 脚注・文末脚注の id と、既存図形を持つ base への画像追記の `docPr` id の一意性を load.rs に足す。

### n1（nit）: Rust の `refused()` の「base は変わらない」は不変の `&[u8]` を比べており常に真
- 根拠: `tests/load.rs` の `refused`。意味があるのは `Err` でバイトが返らない半分だけ。JS の e2e 側は実際にバッファを比べている。
- 修正案: コメントで「Rust 側は型で保証」と書くか、比較を外す。

### n2（nit）: `section_tail` が base をもう一度 `from_bytes` する
- 根拠: carrier 判定のために scratch を丸ごと解析するので、大きい文書で読み込みが約 2 倍になる（S1 の 200 ページの計測対象）。
- 修正案: 当面はこのままでよい。計測で問題になれば ooxml-docx に「最後の段落に区切りを置けるか」を問う読み取り API を足す。

### n3（nit）: 変更履歴 on / 保護の base の拒否パスが `updateFields` の有無で変わる
- 根拠: opt-in 無しは `/base`、有りは `/settings/updateFields`（`enable_update_fields_on_open` が先に拒否する）。JS はその前に
  `TRACK_CHANGES_ON` で止めるので利用者には見えない。
- 修正案: 必要なら Rust 側でゲートを先に見て `/base` に揃える。

### n4（nit）: 足りない組み込みスタイルの定義エラーのパスが `styles.default.X`
- 根拠: `resolveLoadStyles` の `define`。`styles.default` は load では拒否される option なので、利用者が指定できないパスを返しうる。
- 修正案: 参照元の段落のパスを使う。

## 確認したこと（問題なし）
- 書き込みゲート 3 種と `updateFields` の opt-in、`BaseMismatch`、`NO_SECTION_PROPERTIES`、`EVEN_HEADERS_OFF`、`STYLE_EXISTS`、
  `UNKNOWN_STYLE`、`BOOKMARK_EXISTS`: すべて `Err` でバイトを返さない。
- 2 節の base に `page` を与えた追記: 書式は `offset + i`（追記側の節）に入り、base の 2 節は変わらない。
  手書き変異（`format_section(offset + i, …)` → `format_section(i, …)`）で load.rs の 3 件が落ちる。
- 最後の段落がコメント範囲・`fldSimple` を持つ base、最初の追記段落がハイパーリンク・`PAGEREF` の場合は正しく追記される。
- 敵対的入力: DTD 入りの `document.xml` は `DtdNotAllowed`、壊れた zip は `Zip`、styles part 無しはスタイル追加時だけ
  `NoStylesPart`。panic なし。
- #969 との干渉: `merge-tree` で衝突は ADR の末尾だけ。#969 の `write_pages`（`replace_run_with_page_field`）と表幅の変更は
  この PR の `doc.rs` / `normalize.mjs` の変更と重ならない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 4）
