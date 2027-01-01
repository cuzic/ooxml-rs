# PR #941 レビュー（Opus, round 2）

対象: loop-du8 @ 5935f34a824c3df6a536fc59e30c413ddfce27ce

## 結論（先に）
round 1 の M1・M2・m1〜m4・n1・n2 は挙動で解消を確認した。main の取り込み（bb1339be）で du4/du5/du6/du10/du12/dg14/dg15 の
中身は落ちていない。ただし画像を du10 の `Item` に載せた結果、画像は文字数 0 の run なので、文字位置で後から入れるフィールド・
後方ブックマークへのリンク・ブックマーク境界と同じ位置に来ると、**`Ok` のまま** inline の順序やブックマークの範囲が plan と変わる（M1）。
新しい拒否「フィールド・後方リンクの後の画像」はテストが無く、間にテキストがあって正しく書ける入力まで拒否する（m1）。
converged: no。

## 前ラウンドの解消状況
- M1（altText.name/title の拒否）: 解消。`doc_pr_name_and_title_are_read_back` と JS の readback が通る。拒否テストは消えた。
- M2（main との衝突、TOC 後・hyperlink と同段落・番号付き段落・読み込んだ base）: 解消。画像は TOC 挿入前に項目ごとの経路で入る。
  TOC の後の段落・同段落の外部リンク・番号付き段落・base 上の part 再利用のテストがあり、プローブでも `a[IMG]<L>b` など正しい。
  ただし同段落のフィールド・後方リンク・ブックマーク境界との組み合わせに穴が残る（→ M1）。
- m1（flipV）: 解消。Rust の `flip_vertical: false` 変異も、JS の flipV→flipH 変異もテストで落ちる。
- m2（拒否を読み込んだ base でも）: 解消。`refused_media` が base 上でも拒否を確かめ、base のバイトが変わらないことを assert する。
- m3（JS の 64 MiB 超）: 解消。`MAX_MEDIA_TOTAL` を倍にする変異が落ちる。
- m4（altText なしの name）: 解消。`name=""`（upstream と同じ）、ADR note に記録。
- n1: 解消（1 件ごとの検査を削除）。n2: 解消（round→trunc の変異が落ちる）。

## 確認したこと
- 手元: `cargo test -p ooxml-docx-wasm --all-features`（unit 12 + plan 40 ok）、`packages/docx/build.sh`、
  `node --test packages/docx/test/*.test.mjs`（81/81 ok）。heavy.sh は xlsx oracle の長時間実行が持っていたため、
  systemd-run のメモリ上限の下で直接回した。`ooxml-docx` 本体のテストは CI（緑）に任せた。
- 取り込みの確認: `git diff bb1339be^2 bb1339be` で main 側から消えた行は、引数が増えた `build_with`/`apply_items`/`build`
  の呼び出しと、置き換えた `LATER_KINDS`・`ParagraphChild`・toPlan の戻り値だけ。du6 の `apply_list`、du12 の TOC 挿入、
  du10 の `apply_later`、dg14 の `ImageOptions::{name,title}` は残っている。
- upstream（`~/ref/docx-9.21.0/src/file/paragraph/paragraph.ts:145-152`）は children を順にそのまま書くので、
  下のどの並びも upstream は普通に書く。
- プローブ（一時的な統合テスト。コミットしない）の結果。`{`/`}` は bookmarkStart/End、`<L…L>` はハイパーリンク:

  | plan の並び | 出力 | 判定 |
  | --- | --- | --- |
  | `a, img, SEQ, b` | `a[SEQ][IMG]b` | 順序が逆（M1） |
  | `a, img, link→後方bm, b` | `a<L>[IMG]b` | 順序が逆（M1） |
  | `bm{a, img}, b` | `{a}[IMG]b` | 画像がブックマークの外（M1） |
  | `bm{img, a}` | `[IMG]{a}` | 画像がブックマークの外（M1） |
  | `bm{img}` | `InvalidPlan …/inlines` | upstream は書ける（m2） |
  | `a, img, SEQ`（末尾） | `a[IMG][SEQ]` | 正しい |
  | `a, bm{b}, img, c` / `a, img, bm{b}` | 正しい | |
  | `a, SEQ, img` / `img, SEQ, b` / `a, link→後方, img` | `UnsupportedInUnit` | 新しい拒否 |
  | `a, SEQ, b, img` | `UnsupportedInUnit` | 過剰拒否（m1） |

- 変異: 新しい拒否（`if later.len() > first`）を外してもテストは全部通る（テストが無い）。外すと `a, SEQ, b, img` は
  `a[SEQ]b[IMG]` と正しく書け、`a, SEQ, img` は `a[IMG][SEQ]` と誤る。つまり誤るのは「同じ文字位置」のときだけ。
  JS の `name` を空なら落とす変異は生き残るが、Rust が `Some("")` を補うので同値（指摘にしない）。

## Findings

### M1（Major）: 画像と同じ文字位置の後置項目・ブックマーク境界が `Ok` のまま plan と違う位置に書かれる
- 根拠: 上の表。`apply_later`（doc.rs の anchor 探索）は `len > 0 && end == offset` の run の後に入れるので、
  文字数 0 の画像 run を飛ばしてその前に入る（`a, img, SEQ, b` → `a[SEQ][IMG]b`、後方ブックマークへのリンクも同じ）。
  ブックマークは文字範囲（`BookmarkRange::Match`）で付けるので、範囲の端にある画像は範囲の外に出る
  （`bm{a, img}` → `{a}[IMG]`、`bm{img, a}` → `[IMG]{a}`）。JS からは `new Paragraph({children:[new TextRun("a"), new ImageRun(…), new SequentialIdentifier("F"), new TextRun("b")]})`
  や `new Bookmark({id, children:[new TextRun("Fig"), new ImageRun(…)]})` で起き、エラーにならない。
  5935f34a は「Bookmark の中の画像」を media の一覧に入れるテストを足しているので、ブックマーク内の画像は想定した経路。
- 修正案: du10 がブックマーク境界で使っている `after_marker` と同じ扱いにする。後置項目の直前（同じ offset）に画像があり、
  offset が段落末でないときは、その画像 run を anchor にする（画像は後置項目より前にしか来ないので順序は正しくなる）か拒否する。
  ブックマークの始点・終点に画像が接するときは `UnsupportedInUnit` にする（ooxml-docx に run 単位の範囲が無い限り）。
  上の 4 ケースのテストを足す。

### m1（Minor）: 新しい拒否「フィールド・後方リンクの後の画像」にテストが無く、書ける入力まで拒否する
- 根拠: 拒否を外す変異でテストが全部通る。外すと `a, SEQ, b, img` は正しく書ける（誤るのは後置項目と画像が同じ文字位置のときだけ）。
  キャプション段落（「Figure [SEQ]: 説明 [画像]」）のような upstream で普通の入力を拒否する。ADR note の統合の段落に書いてあるが、
  Known differences の行には無い。
- 修正案: 拒否を「後置項目と同じ offset の画像」に絞る（M1 と同じ条件）か、今のまま残すなら Known differences に書く。
  どちらでも `UnsupportedInUnit` と path のテストを付け、拒否時に base が変わらないことも確かめる。

### m2（Minor）: 画像だけのブックマークが `InvalidPlan` になる
- 根拠: `bm{img}` → `InvalidPlan /sections/0/blocks/0/inlines/0/inlines`（「a bookmark must cover text」）。upstream は書ける。
  JS から見ると利用者の入力が不正扱いされる。
- 修正案: 画像だけのブックマークは `UnsupportedInUnit` にして Known differences に書く（M1 の境界の拒否と一緒に）。

## 他の PR
#937（du9）・#938（du11）・#940（du7）が同じ `plan.rs`/`doc.rs`/`normalize.mjs` に触る。先にマージされた方に後の PR が追従する。

## main と CI
- `git merge-tree` で main（1c4a60d4 時点の origin/main）とは衝突しない。
- `gh pr checks 941`（head 5935f34a）: Rust（test/clippy/codegen）、DOCX package tests、libreoffice が pass。残りは skipping。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
