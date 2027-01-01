# PR #938 レビュー（Opus, round 2）

対象: loop-du11 @ e27a4ab2b63b0034f101eb16a472b3db4554b7fe

## 結論（先に）
main 側を採って du11 を載せ直した取り込みは、main の変更を落としていない（main との差分は追加だけで、main のテストは消えていない）。
注の無い文書は main と同じバイトになる。`Item::NoteRef` の配置は、表のセル・2 つ目の section・画像と PAGE の隣・連続・
bookmark の中・読み込んだ base・注を既に持つ base で正しく、注の段落のリンク・フィールド・bookmark・画像・リストも
`footnotes.xml.rels` の重複やぶら下がり無しで書かれる。新しく見つけたのは過剰拒否 1 件（Minor）と nit 1 件だけ。
converged: yes。

## 前ラウンドの解消状況
- **M1（解消）**: `git merge-tree --write-tree origin/main HEAD`（main = 64f89cb3）は衝突なし。`git diff origin/main HEAD` の削除行は
  置き換えだけ（`Written { .. }` → `Written::new`、`names` の引き回し、LATER_FIELDS/KINDS、d.ts の union、`resolveLists` の引数など）で、
  du4–du10・du12・dg14・dg15 のコードとテストは残っている（テストファイルは 503 行追加・10 行変更のみ）。round 1 の 6 点:
  1. 参照は `Item::NoteRef` として main の item モデルに載った（下の配置プローブ）。
  2. 注の段落の hyperlink・field・bookmark・画像は `write_notes` で書かれる（プローブ richNote）。
  3. 注の段落のリストは `apply_list` で `numPr` が付く（同上、`#num`）。
  4. 注の中の TOC・表は `UnsupportedInUnit`。
  5. `footnotes`/`footnoteRef` は LATER_* から外れ、main の later-unit テストは `border` に置き換わった。
  6. `FootnoteReference` の改名は注があるときだけ拒否、known-differences に記録。注の無い文書では改名が通り、main と同じバイト（下）。
- **m1（解消）**: ADR-0038「Linear build (#859)」に二乗であることと計測値、follow-up #942（OPEN）が書かれた。
- **n1（解消）**: `docxjs-readback.py` に注の part も numbering part も無い `sdk-HelloO14.docx` を渡すと `footnotes: [] endnotes: []` を返す。

## 確認したこと（指摘なし）
- **注の無い文書のバイト一致**: main（ef924649…）と PR（38e9476a…）の Wasm をそれぞれ別の target で build し、同じ `created` で
  5 文書（単純、link+bookmark+PAGEREF、表+2 section+header の PAGE、リスト+TOC、画像+`FootnoteReference` を別名にした style）を
  作った。plan の JSON も docx のバイトも 5/5 一致。
- **参照の配置**（PR の Wasm、document.xml と footnotes.xml を読んだ）:
  - 表のセル（2 行 2 列の 3 セル＋表の後の段落）: 参照はセル内の正しい位置、id と注本文の対応も正しい（後述の id 順を除く）。
  - 2 つ目の section: `s2` の後、`x` の前。
  - 画像・PAGE の隣: `[IMG] ref [IMG] t ref PAGE ref` が plan 順。PAGE を先頭に置いた場合も PAGE の後に参照。
  - 連続: `a f1 f2 e1 f3 b`、段落先頭の `f1 f2 b` とも plan 順。
  - bookmark: 中（`a ref b` を囲む）は bookmarkStart/End が外側に正しく付く。bookmark の直後の参照も正しい。
    bookmark の端に参照がある場合と、後の bookmark へのリンクの直後の参照は `UnsupportedInUnit`（画像と同じ規則、ADR に記録済み）。
  - hyperlink の中: JS の `ExternalHyperlink`/`InternalHyperlink` が children に参照を受けない（du10 からの既存の制約）。
    リンクの直後の参照は正しい位置。PAGEREF・SEQ の直前の参照も正しい（フィールドが参照の後ろ）。
  - 読み込んだ base（`sdk-HelloO14`、`poi-FldSimple`）: 参照・注・注内のリンクの rel が正しい。表の plan は `poi-FldSimple` で可、
    `sdk-HelloO14` は main と同じ `UnresolvedSibling`。
  - 注を既に持つ base（`sdk-ftEdNote`、脚注 2・3、文末脚注 1–3）: 新しい注は 4（表の場合 4・5）から振られ、既存の注と参照は変わらない。
- **注の段落の中身**: 脚注 1 に `text, ExternalHyperlink, ImageRun, Bookmark, PageReference, SequentialIdentifier` と番号付き段落、
  脚注 2 に 2 つのリンクと画像。`footnotes.xml.rels` は `rId1..rId4`（hyperlink 3、image 1。2 つ目の画像は同じ rel を共有）で重複・
  ぶら下がり無し、media も存在する。`wp:docPr` の id は本文・header・脚注を通して一意（1,2 / 3 / 4,5）。bookmark の `w:id` も
  本文と脚注を通して一意。注の中のリンクから本文の bookmark への hyperlink と PAGEREF は書ける。
- **拒否の幅**（upstream 9.21.0 と比べて）: 表（upstream は `Paragraph | Table` を受ける）・TOC・PAGE・注の中の参照・header/footer の参照・
  未参照・2 回参照はすべて ADR du11 note と known-differences に記録済み。ooxml-docx の `add_*_blocks` が段落しか受けないので表の拒否は
  必要。注の段落の先頭のフィールドと後の bookmark へのリンクの拒否は main の本文でも同じ（du10 の既存の制約）。
- **テスト**: 手元で `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`（`--test-threads=2`）全緑、clippy 同範囲、
  build.sh 後の `node --test packages/docx/test/*.test.mjs`（下の「手元」）。CI は全ジョブ緑。

## 表の中の参照と `w:id` の順序
表を含む本文ではセルが後ろから書かれるので、プローブ `cell` の本文の参照は文書順に `w:id` 3, 2, 1, 4 になる（注本文との対応は正しい）。
これは Major ではないと判断する:
- Word は脚注・文末脚注の番号を参照の位置から自動で振る（ECMA-376 の `footnoteReference` は `customMarkFollows` が無ければ自動番号。
  `w:id` は参照と注を結ぶ鍵で、表示番号ではない）。表示は 1, 2, 3, 4 のまま。
- LibreOffice も注を参照の位置に取り込んで自動番号を振るので、`w:id` の順は表示に出ない。
- python-docx 1.2.0 には脚注の API が無い。`docxjs-readback.py` は id 順に読むが、テストは id と参照の対応で確かめている。
- `footnotes.xml` を part の順に並べて番号を付けるツール（独自の変換器など）では順が変わりうるが、それは upstream の key 順の出力でも
  同じ（upstream は `parseFloat(key)` をそのまま id にする）。ADR du11 note に記録済み。

## Findings

### m1（Minor）: 本文のリンクや PAGEREF が注の中の bookmark を指すと `UnknownBookmark` で拒否される
- 根拠: `new Document({ sections: [{ children: [P([T('b'), F(1)]), P([new InternalHyperlink({ anchor: 'nb', … })])] }],
  footnotes: { 1: { children: [P([new Bookmark({ id: 'nb', children: [T('B')] })])] } } })` は
  `UnknownBookmark` "no bookmark named nb"（`/sections/0/blocks/1/inlines/0`）。本文の `PageReference('nb')` も `no bookmark named "nb"`。
  本文の `later` を `apply_later` が処理する時点（`build_with` の本文ループの後・`write_tree` の中）では、注の段落の bookmark は
  まだ無い（`write_notes` が最後に付ける）。plan は bookmark を定義しているので、コードが誤っている。upstream はそのまま書く。
  拒否なので出力は無く（`Err ⇒ 無出力`）、安全側。ADR du11 note と known-differences には書かれていない。
- 修正案: `write_notes` の後に本文の `later` をまとめて処理するか、それが大きいなら本文から注の bookmark への参照を
  `UnsupportedInUnit`（参照の path）で拒否して ADR と known-differences に書く。どちらもテストを付ける。follow-up でよい。

### n1（nit）: 本文と注で bookmark 名が重なると、本文の側を指して `BookmarkExists` になる
- 根拠: 本文 `b1` と脚注 `B1` で `BookmarkExists` は `/sections/0/blocks/0/inlines/0/name`。注を先に prepare するので、文書順で先の本文が
  「2 つ目」として報告される。拒否自体は正しい。
- 修正案: そのままでよい。気になるなら prepare の順を本文→注にする。

## 他の PR との干渉
#956（test/docxjs-vendor-demos）と `docs/adr/0038-docxjs-compatible-api.md` の末尾で衝突する（どちらも末尾に note を足す）。
後からマージする側で main を取り込む。

## 手元
- `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2`: 全緑。
- `cargo clippy -p ooxml-docx -p ooxml-docx-wasm --all-targets --all-features -- -D warnings`: 警告なし。
- `bash packages/docx/build.sh` 後の `node --test packages/docx/test/*.test.mjs`: 124/124。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
