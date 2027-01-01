# PR #1011 レビュー（Opus, round 3）

対象: fix/docxjs-959-note-bookmarks @ 2447fbc921ac993b4fcacf7e4a79cc0e93162ff3

## 結論（先に）
round 2 の M1 は挙動で解消を確認した。body の PAGEREF だけが note の bookmark を指すプランは、段落、table のセル、
TOC の後（間に段落を挟む場合とセルの場合）のどれでも `Ok` になる。body から note への参照が無いプランは、main と同じ結果になる。
新しい分岐による退行は見つからなかった。converged: yes。

## 前ラウンドの解消状況
- M1（body の PAGEREF だけで note の bookmark を指すと `UnknownBookmark`）: 解消。
  `resolve_later` の `cross` 判定が `What::Field(FieldSpec::PageRef { bookmark, .. })` も見るようになった。
  変異（この腕を消す）で `pageref_alone_reaches_a_note_bookmark` が落ちることも確かめた。

## プローブ
PR の head に origin/main（65b4639b）を手元でマージした木と origin/main の木で、同じプローブを回して比べた。
main 側では #1011 の後に `ooxml-docx` の `insert_field.rs` と `notes.rs` が変わっているため、マージ後の木で比べている。
ターゲットディレクトリは木ごとに分けた。共有すると片方のビルドを使い回してしまう。
プランは 320 個。body 20 種、footnote 4 種（なし、bookmark `nf`、`nf` と body の `later` への PAGEREF、本文だけ）、
base 4 種（blank、sdk-TOC2、sdk-ftEdNote、sdk-HelloO14。`base.sha256` 付き）の組み合わせ。
各プランで `build` の結果を記録し、`Ok` の場合は 1 つずつ処理する経路（`build_with(.., false)`）と同じバイトになるかも確かめた。

- 差が出たのは 30 プランで、どれも body が `nf`（または `NF`）を PAGEREF か link で指し、footnote が `nf` を定義するもの。
  これ以外の 290 プランは、main とバイトまたは拒否の code と path が一致する。
- M1 のケース（blank base、footnote `nf`）:
  - 段落の PAGEREF、`NF` への PAGEREF（大文字小文字の違い）、セルの PAGEREF、TOC の後のセルの PAGEREF、
    TOC の後に段落を挟んだ PAGEREF: すべて `Ok`。1 つずつ処理する経路とバイトが一致する。
  - ftEdNote と HelloO14 の base でも、段落の PAGEREF と大文字小文字の違うケースは `Ok`。
    HelloO14 のセルのケースは、main でも PR でも `UnresolvedSibling` になる。これは table の挿入位置の問題で、この PR とは関係しない。
- 退行の確認:
  - 後ろで定義される body の bookmark への PAGEREF（`later` と `LATER`、段落とセル）: main と同じバイト。
    名前は `doc.bookmark_names()` を小文字にして比べる。この時点では body の bookmark がすでにあるので、cross にならない。
  - どこにも無い名前への PAGEREF（段落、セル、TOC の後、TOC の前の `_Toc1`）: PR でも main と同じ code と path で
    `UnknownBookmark` を返す。cross 側に入っても結果は `Err` だけになる。`build` はメモリ上で組み立てて、`Err` のときはバイトを返さない。
    `tests/plan.rs` の `refused` も、base が変わらないことを確かめている。
  - `_Toc` の id の順序: note を指さない TOC のプラン（`toc_bm`、`toc_pr_later`、`toc_page`）は main とバイトが一致する。
    したがって、`_Toc` の id は main と同じ順で振られる。
  - note から body への PAGEREF があって、body 側の名前が無いプラン: body に拒否が無ければ note の path で
    `UnknownBookmark` を返す。これは ADR に書かれた順序のとおり。
- 手元: マージした木で `cargo test -p ooxml-docx-wasm --all-features` を回し、lib 24、plan 31、その他 72 のテストがすべて通った。
- CI（2447fbc9）: Rust（test、clippy、codegen）、DOCX package、docx-JS harness が pass。この時点で libreoffice はまだ pending。

## Findings
なし。

## その他（この PR の外、main からある挙動）
- TOC の直後の段落にフィールドがあると、TOC を書くときに `InsideField /sections/0/blocks/<toc>` で拒否される。
  PAGEREF の参照先が note、後ろの body、前の body のどれでも同じで、PAGE フィールドでも起きる。main でも同じ結果になる。
  link や、間に段落を挟んだ場合は起きない。docx.js で TOC の直後にページ番号を置く文書が当たる可能性がある。
  別の Issue にすることを提案する。
- `git merge-tree` で origin/main（65b4639b）と衝突しない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
