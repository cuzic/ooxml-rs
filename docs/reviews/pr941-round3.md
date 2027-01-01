# PR #941 レビュー（Opus, round 3）

対象: loop-du8 @ ed2f84f9422fd4912f9e3cc4e28e4f7b17bc24da

## 結論（先に）
round 2 の M1・m1・m2 は、指摘した並びについては挙動で解消を確認した。画像が 2 枚以上続く場合、段落の先頭や末尾にある場合、
改行やタブがある場合、番号付き段落、読み込んだ base でも、同じ文字位置の項目は plan の順に書かれる。
ただし、先に置いた画像の数を数えて飛ばす処理は、飛ばしたい数が残ったまま文字位置を越えても止まらない。
そのため `a, img, 後方リンク, SEQ, b, img` のような並びでは、フィールドが後ろの別の画像の後ろに、**`Ok` のまま**書かれる（M1）。
converged: no。

## 前ラウンドの解消状況
- M1（同じ文字位置の後置項目とブックマーク境界）: 指摘した 4 ケースは解消した。`a img SEQ b` は `a[IMG][SEQ]b`、`a img L b` は `a[IMG]<L>b` になり、
  `bm{a img}` と `bm{img a}` は `UnsupportedInUnit` で拒否される。ただし、後方リンクと組み合わせると新しい誤りが出る（→ M1）。
- m1（過剰拒否とテスト）: 解消した。拒否は「同じ文字位置」の場合だけになった。`a SEQ b img` は書ける。SEQ とリンクのそれぞれに、
  `UnsupportedInUnit`、path、base が変わらないことのテストがある。ADR の Known differences にも書かれている。
- m2（画像だけのブックマーク）: 解消した。`bm{img}` は `UnsupportedInUnit`（`…/inlines`）になる。Known differences にも書かれている。

## 確認したこと
- 手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`（全部 ok）、同じ範囲の clippy `-D warnings`（ok）、
  `packages/docx/build.sh`、`node --test packages/docx/test/*.test.mjs`（81/81）。
  `node packages/docx/scripts/gen-contracts.mjs --check` は exit 0。このコマンドは CI の `packages/docx/test/ci-node.sh` と同じもの。
  tsc の型テスト（`imports*.mts`）は CI に任せた。
- upstream（`~/ref/docx-9.21.0/src/file/paragraph/paragraph.ts`）は children を順にそのまま書く。したがって、下の並びはどれも upstream では plan の順に書かれる。
- プローブ（一時的な統合テスト。コミットしない）。blank base と読み込んだ base で同じ結果になった。`<L…L>` はハイパーリンク、`{`/`}` はブックマークを表す。
  後方リンクの飛び先 `later` は次の段落にある:

  | plan の並び | 出力 | 判定 |
  | --- | --- | --- |
  | `a img SEQ b` / `img img SEQ b` / `a img img SEQ b img` | plan の順 | 正しい |
  | `a br img SEQ b` / `br img SEQ b` / `a tab img SEQ b` / `a img br SEQ b` | plan の順 | 正しい（br・tab は文字数に入る） |
  | `a img SEQ SEQ b` / `a img L L b` / `a img SEQ b SEQ c` / `a img SEQ`（末尾） | plan の順 | 正しい |
  | `a Lext img SEQ b` / `a img PAGEREF b img` / `a img L b img` | plan の順 | 正しい |
  | `a img L SEQ b img` | `a[IMG]<L>b[IMG][SEQ]` | **SEQ が後ろの画像の後に移る（M1）** |
  | `img L SEQ b img` / `a img L SEQ b img c` | `[IMG]<L>b[IMG][SEQ]` / `a[IMG]<L>b[IMG][SEQ]c` | **同上（M1）** |
  | 番号付き段落の `a img L SEQ b img` | `a[IMG]<L>b[IMG][SEQ]` | **同上（M1）** |
  | `a L SEQ b` / `a L SEQ b img` / `a img L SEQ b` | `UnsupportedContext` | 既存の拒否（du10）。リンクの run の直後にはフィールドを置けない |
  | `z bm{a img b}` / `z img bm{a}` / `z bm{a} img c` / `z bm{a br img b}` / `z bm{a bm2{b} img c}` | plan の順 | 正しい（拒否は端だけ） |
- 表のセルは #940（du7）がまだマージされていないので確かめていない。画像が入ったハイパーリンクは、plan が
  「a hyperlink holds exactly one run」で拒否する。空のテキストの run は plan が `InvalidPlan` で拒否するので、文字数 0 の run として画像と混ざることはない。

## Findings

### M1（Major）: 先に置いた画像の数がリンクの分だけずれて余り、フィールドが後ろの別の画像の後に `Ok` のまま書かれる
- 根拠: `apply_later` の anchor 探索（doc.rs。`let mut skip = l.imgs_before; let mut past = offset == 0;` のループ）。
  `a, img, L(→later), SEQ, b, img` では、SEQ の `imgs_before` は 1（offset 1 にある最初の画像）になる。リンクを先に置くと、SEQ の offset は
  `grew` だけずれて 5 になり、anchor はリンクの run `jump` になる。このとき `skip = imgs_before = 1` に戻る。画像はリンクより前にあるので、
  ここで飛ばすべき画像はもう無い。それでも `past` は文字位置を越えても true のままなので、`b` の後の文字数 0 の run（2 枚目の画像）が
  anchor になり、SEQ は `a[IMG]<L>b[IMG][SEQ]` のようにその後ろに入る。画像が無い `a L SEQ b` は `UnsupportedContext` で拒否されるのに、
  前後に画像があるとその拒否をすり抜けて誤った位置に書かれる。JS では
  `new Paragraph({children:[new TextRun("a"), new ImageRun(…), new InternalHyperlink({anchor:"later", children:[new TextRun("jump")]}), new SequentialIdentifier("F"), new TextRun("b"), new ImageRun(…)]})`
  で起きる（飛び先のブックマークは後の段落にある）。段落の先頭（`img L SEQ b img`）、番号付き段落、読み込んだ base でも同じ結果になる。
- 修正案: 文字数 0 の run を飛ばすのは、文字位置ちょうどで終わる run の直後に続く間だけにする。`end > offset` になったら探索をやめるか
  `past = false` に戻す。そうすれば上の並びは `a L SEQ b` と同じく `UnsupportedContext` になる。`a img L SEQ b img` と `img L SEQ b img` の
  テストを足す（拒否か正しい順序のどちらかを確かめる）。

## 他の PR
#937（du9）、#938（du11）、#940（du7）が同じ `plan.rs`・`doc.rs` に触る。表のセルの中の画像は、#940 がマージされた後に追従する側で確かめる。

## main と CI
- `git merge-tree --write-tree origin/main HEAD`: 衝突しない。origin/main は d1da5adb で、PR head に含まれている。
- `gh pr checks 941`（head ed2f84f9）: Rust（test/clippy/codegen）、DOCX package tests、changes が pass。libreoffice は pending。残りは skipping。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
