# PR #1011 レビュー（Opus, round 1）

対象: fix/docxjs-959-note-bookmarks @ f0377bf83debbcc57bb812652df6831072ddabf0

## 結論（先に）
cross-story のリンクと PAGEREF は flat と table の両経路で解決し、拒否はバイトを返さない。ただし、note の bookmark の書き込みが TOC より前に移ったため、cross-story のリンクが無いプランでもバイトが変わる。fromHeadings の TOC と note の bookmark を持つプランでは bookmark の `w:id` が振り直される。ADR のノートは「unchanged」と書いているので、これは文書と挙動の食い違いになる（M1）。また、table 経路で note の deferred 項目を落とす変異がどのテストにも捕まらない（M2）。converged: no。

## 前ラウンドの解消状況
round 1 なので無し。#959 の m1（body → note の link/PAGEREF）と n1（重複を後のコピーで拒否）は、挙動としては直っている（プローブで確認）。

## Findings

### M1（Major）: cross-story のリンクが無いプランでもバイトが変わる（bookmark の id）。ADR のノートはこれと食い違う
- 根拠: main（8cf93693）と PR に同じ計測を入れ、`build_with` の入力と出力のハッシュを記録して比べた。対象は ooxml-docx-wasm の全テストで約 1,600 プラン、加えて手書きのプローブが 875 プラン（body 5 種 × footnote 5 種 × endnote 5 種に、blank と fixture 5 件の base を掛けたもの）。バイトが変わったのは 40 プランで、どれも `"fill":"fromHeadings"` の TOC と note 内の bookmark を持っていた。cross-story のリンクを含むものは無い。差分はすべて `w:bookmarkStart/End` の `w:id` の振り直しだった。例:
  main では `_Toc1` が `w:id="1"`、endnote の `nb2` が `w:id="2"`。PR では逆に `nb2` が `1`、`_Toc1` が `2`。
  原因: `write_notes` が note の bookmark を書く処理が TOC の挿入より前に移った。`heading_entries` は全 part の `annotation_id` の最大値から採番する（crates/ooxml-docx/src/toc.rs:512-522）。
  ファイルは壊れない（id は一意のまま）。ただし ADR-0038 の追記にある「Bytes of plans without a link that crosses stories are unchanged」は誤り。
- 修正案: いちばん安いのは、ADR のノートを直すこと。「fromHeadings の TOC と note の bookmark が両方あると、id の順が変わる（note が先）」と書き、その出力を固定するテストを 1 本足す。元の順序を保ちたいなら、TOC を note の項目より先に挿入する（G10 は body の link/field が入った後に走ればよい）。

### M2（Major）: table 経路で note の deferred 項目を扱う処理にテストが無い
- 根拠: 変異として、`write_tree` の `later.extend(write_notes(doc, notes, &w.noted, media, blank)?)` を `let _ = write_notes(...)?;` に置き換えた。note の hyperlink と field が黙って消える変異だが、`cargo test -p ooxml-docx-wasm --all-features` は全件通る。
  `links_cross_body_and_notes` は段落だけのプランなので flat 経路しか通らない。JS e2e も同じ。PR 本文は「flat and table paths」と書いている。
  この行は今では、table のある body で note の link/field が入る唯一の場所でもある（main では `write_notes` の中の `apply_later` だった）。
  プローブ（body に table と cross-story の link/PAGEREF、footnote に外部リンクと body への内部リンク、endnote に PAGEREF）では、PR の挙動は正しかった。
- 修正案: `links_cross_body_and_notes` に、body に table を含む変種を 1 つ足す。中身は、table のセルから note の bookmark への link と PAGEREF、note の中の外部リンクで、batch と loop のバイトが一致することも確かめる。

### m1（Minor）: 拒否の優先順位の変化が記録されていない
- 根拠: body を先に prepare するようになった。そのため body の拒否はすべて、note の拒否より先に報告される。例えば Document.load の base で TOC の `fill` が不正、かつ footnote と endnote に同じ名前の bookmark がある場合、main は `BookmarkExists /endnotes/...` を返し、PR は `InvalidPlan /sections/0/blocks/N/fill` を返す（プローブで 48 プラン）。ADR のノートには、重複名の順序しか書いていない。
- 修正案: ノートに「body の拒否は note の拒否より先に報告される」と 1 文足す。

### n1（nit）: `write_notes` の doc コメントが古い
- 根拠: 「Done last, so no story is added after a note story's index is looked up.」とあるが、今はこの後に `apply_later` と TOC が走る。不変条件（story を追加しない）自体は保たれている。
- 修正案: 「before `apply_later` and the TOCs, neither of which adds a story」のように直す。

## その他の確認
- Err ⇒ byte-identical: build はメモリ上で行い、`Err` ならバイトを返さない。body を書いた後に note の項目で拒否される経路（`UnknownBookmark`、重複）も `Err` だけを返す。plan.rs の `refused` は base の不変も確かめている。
- `tests/plan.rs` の期待値の変更は、#959 n1 の要求どおり（後のコピー = note を指す）。妥当。
- #1002（open）とは `git merge-tree` で衝突しない。#1002 の batch はすべての段落が runs だけのときに限られ、note 参照を持つ段落は loop に回る。このため `w.later` と `w.noted` は batch 経路では空で、意味上の干渉も無い。
- PAGEREF は dirty field として入り、キャッシュ値を持たないので、note 先でも body と同じ扱い。story をまたぐ internal hyperlink と PAGEREF が Word で実際に飛ぶかは、この環境では確かめていない。ADR は「upstream は名前を検査しない」とだけ主張していて、その範囲では正しい。
- 手書き変異: body と note の deferred 項目の順序を入れ替える変異は、テストで落ちない（拒否の順序以外は影響しないので許容）。
- CI: Rust、DOCX package（Node）、docx-JS harness、libreoffice はすべて pass。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）
