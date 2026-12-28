# ooxml-docx: 目次のエントリを見出しから作る（_Toc ブックマークと PAGEREF）

親: #726 G10（後半。dg10a の後）。

## 目的
ADR-0038 §1b の blank の場合（`fill: "fromHeadings"`）: upstream は、キャッシュの無い `TableOfContents` を pack のときに埋める
（`src/file/table-of-contents/heading-entries.ts` の `fillTablesOfContents`、`src/file/document/body/body.ts:178`）。
手順は、スイッチが選ぶ見出しを集め、見出しの段落に `_Toc<n>` のブックマークを付け、見出しごとに 1 つのエントリ段落を書く。
エントリ段落の中身は、`InternalHyperlink` と dirty で結果が空の `PAGEREF` である。
ページ番号は見積もらない（`pageNumbers` オプション、つまり `docx/layout` は契約の外なので、listNumbers もない）。

## upstream のソース
`docx` 9.21.0 を、リポジトリの外の一時ディレクトリに `git clone --depth 1 --branch 9.21.0 https://github.com/dolanmiu/docx` して読む。
信頼しない入力として読むだけにし、npm install もスクリプトの実行もしない（AGENTS.md の安全規則）。ネットワークが無ければ、PR の Open questions に書いて止める。

## スコープ
- `TocContent` に `FromHeadings` を足す。`insert_table_of_contents(place, spec)` は、呼び出し時点の main story の見出しからエントリを作る。
  wasm は、ほかのブロックをすべて作った後にこの呼び出しを行う。その間、置き場所の `ParaRef` は変わらない
  （後ろに足した段落は、前の段落の番号を変えないため）。この使い方を doc コメントに書く。
- 見出しの判定は `heading-entries.ts` をそのまま移す。行番号をコメントに書く:
  - `levelIn`: `\b`、`\t`（id か名前で照合し、大文字小文字を区別しない）、`\o`（スイッチがどれも無いときは 1–9）、`\u`。
    本文が空白だけの段落は除く。
  - `headingLevelOf`: スタイル名か id が `/^heading ?([1-9])$/i` に合うもの。
  - `styleOutlineLevelOf`: `basedOn` を辿る。深さの上限は、スタイルの数を超えたら止める。
  - `textOf`: フィールドの結果だけを読む。`w:t`、`w:tab`、`w:br`（`textWrapping`）、`w:cr`、`w:noBreakHyphen` の扱いも同ファイルのとおり。
  - 対象は body 直下と、表・SDT・customXml の中の段落（`blocksOf`）。dg10a で作った TOC の SDT の中の段落は除く。
- ブックマーク:
  - 見出しの段落の `w:pPr` の直後に `w:bookmarkStart`、段落の末尾に `w:bookmarkEnd` を置く（upstream の `bookmark()`）。
  - 名前は `_Toc<place>`。place は 1 から数え、全 story の既存のブックマーク名（`Document` が開いたときに集めた集合と、この呼び出しで作った名前）
    にある名前は飛ばす（`nextName`）。
  - id は、全 story のブックマーク id の最大値の次から振る（`bookmarks.rs` の `BookmarkScope.max` と同じ計算）。
  - 2 つ目の TOC: 段落の先頭（pPr の直後）から末尾までを覆う `_Toc` のブックマークを既に持つ見出しは、それを使い回す
    （upstream は 1 つの見出しにブックマークを 1 回だけ付ける）。
- エントリ段落（`contentOf`）:
  - pStyle は `toc N`（dg10a と同じ解決規則）。タブは `right`、位置は text width、leader 付き。
    text width は、TOC を含む section の `w:pgSz/@w:w − w:pgMar/@w:left − @w:right − @w:gutter`（`calculateAvailableTextWidth`。
    `orient` と列の扱いは同関数のとおり）。値が読めなければ 9026（`DEFAULT_AVAILABLE_WIDTH`）。
  - 中身: `\w` / `\x` を反映した title の run（`titleRunsOf`）、`\n` の対象でなければ区切りの run（`\p` の文字か tab）と PAGEREF。
    `\h` があれば、これらを `w:hyperlink w:anchor=<名前> w:history="1"` で包む。
  - PAGEREF は、dg12 の `pub(crate)` の書き出しで、`PAGEREF <名前>` に `\h` を付けたものにする。begin は dirty、結果は空。
  - 最初のエントリの先頭に begin / instr / separate の run。最後に end だけの段落を置く（「As Word writes it」）。
  - 見出しが 1 つも無ければ、空の形（dg10a）のまま書く。
- ゲートと原子性: dg10a と同じ（`Operation::Structure`。clone に全部を書いてから 1 回だけ stage する）。
  見出しの段落に付けるブックマークは挿入点の外の変更なので、doc コメントと ADR の note に書く。
  ADR-0038 §4 により `load` では `Empty` を使い、base の見出しには触れない。
- 拒否（byte-identical）: dg10a の拒否のすべて。加えて、見出しの段落が変更履歴の中にあるとき（`InsideRevision`）と、
  フィールドの中にあるとき（`InsideField`）。ブックマーク id が尽きたとき（`AnnotationIdsExhausted`）。
- ADR-0015 §7 の dg10a の note に「part 2: entries from headings」を書き足す。

## 受け入れ条件
- AGENTS.md の完了の定義。
- テスト:
  - upstream の `heading-entries.spec.ts`（9.21.0）の主なケースを移す。行をコメントに書く: `\o` の範囲、`\t`、`\u`、`\b`、空の見出し、
    `\n`、`\p`、`\w` / `\x`、既存の `_Toc1` があるときの名前の飛ばし、2 つの TOC での使い回し、日本語の Word の base（見出しの id が
    localized で、名前が `heading 1`）。
  - 見出しの段落の変化は、ブックマークの 2 要素だけ。見出し以外の段落と、ほかの part は変わらない。
  - 保存して開き直すと、ブックマークが `bookmarks` から読め、PAGEREF の key が `PAGEREF` になる。
  - 拒否はすべて byte-identical。
- 手書きの変異: `nextName` が既存の名前を飛ばさないようにする、title から `\t` の置き換えを外す、`textOf` でフィールドの命令を読む。
  テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/toc.rs`、`crates/ooxml-docx/src/lib.rs`、`crates/ooxml-docx/src/bookmarks.rs`
  （id と名前の計算を共有するための可視性の変更だけ）、`crates/ooxml-docx/src/insert_field.rs`（`pub(crate)` の変更だけ）
- `crates/ooxml-docx/tests/**`
- `docs/adr/0015-docx-phase3-review-features.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
