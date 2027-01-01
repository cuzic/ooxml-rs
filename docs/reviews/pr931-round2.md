# PR #931 レビュー（Opus, round 2）

対象: loop-du10 @ 7eaab2d2258828a3cb8534859851a19b19bdf973

## 結論（先に）
converged: yes。round 1 の M1・M2 と m1〜m5 は、挙動でもテストでも直っていた。
main の取り込み（778598f0）では、du12 の TOC の処理も du10 の処理も落ちていない。
修正で入った拒否のうち、それまで通っていた入力を新しく拒否するものは無い。新しい Blocker と Major は無い。

## 前ラウンドの解消状況
- M1: 直った。補正量は、リンクを入れる前後の `text_len` の差（`Later::grew`）になった。プローブで確かめた入力は
  `[r("Aあ"), link→l1 "B\r\n日", r("C"), SEQ F, link→l2 "x\r\ny\r\n", r("Dé"), SEQ G, r("E")]` と、次の段落の bookmark l1, l2。
  出力は `Aあ [B/日] C SEQ-F [x/y/] Dé SEQ-G E` で、plan どおりの並び。
- M2: 直った。R1〜R4 を 1 つずつ入れると、それぞれ次のテストが落ちる。
  - R1（補正を 0 にする）: `field_after_deferred_link_keeps_its_place`
  - R2（`format_run` を消す）: `link_run_keeps_its_format`
  - R3（`based_on: None`）: `hyperlink_style_in_a_loaded_base`
  - R4（`ensure_hyperlink_style` を呼ばない）: `hyperlink_style_in_a_loaded_base`
- m1: 直った。Default Paragraph Font も全件を数える。2 つある場合と型が違う場合は `AmbiguousStyle` になり、JS では `STYLE_AMBIGUOUS` に変換される。
- m2: 直った。note の既知差 (1) は、実際の位置の制限（`UnsupportedInUnit` の 3 条件）に書き換えられた。
- m3: 直った。閉じた bookmark は外側が閉じるまで待ち、plan の順に追加される。プローブの結果は次のとおり。
  - `o[A,i[B],C]`: o=1, i=2
  - `o[i[B]]`: XML が `start o, start i, B, end i, end o` になった（round 1 では入れ子が逆だった）
  - `a[b[B]],c[C]` と次の段落 `d[e[E]]`: 1〜5 が plan の順に振られた
  - 外側が閉じた後の SEQ と既知のリンク: 位置も変わらない
  - 入れ子の中での大文字小文字違いの重複: `BookmarkExists` になり、path は内側を指す
- m4: 直った（note の既知差 (7)。拒否リストを入れるかは owner が決める）。
- m5: 直った。JS の `Bookmark` は、どの深さでもリンクを含む子を `UNSUPPORTED_OPTION` にする。note の open question (e) にも書かれた。
- nit: note の「Error codes」に、名前を揃えるのは du 全体の判断だと書かれた。

## main の取り込み（778598f0）
`git show --remerge-diff` で、衝突を解いた 9 ファイルを両側の和集合で確認した。
- `prepare()`: `Block::Toc` の分岐と `new_paragraph(&path, &mut names)` の両方が残っている。
- `LATER_KINDS`: `table`、`image`、`footnoteRef` になった。du10 の `hyperlink`/`bookmark`/`field` と du12 の `toc` は、それぞれ受け付ける側に移った。
- `countBreaks`: toc を飛ばしつつ、bookmark の中まで数える。
- `toPlan(doc, created, base)`: §1b の `fromHeadings→empty`、`expand`、`settings.updateFields` がすべて残っている。
- contracts、index、e2e と model のテスト、ADR の両 note も残っている。

TOC 見出しの bookmark 名は `_Toc…` で、ooxml-docx が空き名を選ぶ。du10 の bookmark 名は先頭の `_` を拒否するので、名前は衝突しない。
現在の main とは `git merge-tree` で衝突しない。

## 新しい拒否と upstream（docx 9.21.0）
- `Bookmark` がリンクを含む場合: upstream は `children: ParagraphChild[]` なので受け付ける。この PR の前も、Rust が Packer の段階で
  `UnsupportedContext`（既知のアンカー）か `UnsupportedInUnit`（後続段落のアンカー）で拒否していた。
  今回は拒否するタイミングがコンストラクタに早まっただけで、新しく拒否される入力は無い。open question (e) に書かれている。
- m3 で bookmark が待つようにした変更: 拒否は増えていない。外側の中にあるフィールドと後続リンクは、前から `unsupported_in_bookmark` で拒否されている。
  外側の後の既知リンクは、プローブで `Ok` になった。
- `UnsupportedInUnit` の条件と分岐はこのラウンドで変わっていない（note の文言だけが変わった）。
  ハイパーリンクの直後のフィールドが `UnsupportedContext` になるのは、前からの既知の制限で、open question (b) にある。

## Findings
Blocker・Major は無い。

### nit
- JS 側で `AmbiguousStyle → STYLE_AMBIGUOUS` と `UnsupportedContext → UNSUPPORTED_CONTEXT` の変換を確かめるテストが無い。Rust 側はコードを確かめている。

## 手元で回したもの
- `cargo test -p ooxml-docx-wasm --all-features`: 24 passed（ほかのテストバイナリも通った）
- `packages/docx/build.sh` の後の `node --test packages/docx/test/`: 37/37
- 上記のプローブと変異（R1〜R4）。どちらもコミットしていない。

CI（`gh pr checks 931`）: Rust の test/clippy/codegen、DOCX package tests、libreoffice、changes がすべて pass。ほかのジョブは対象外で skip。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
