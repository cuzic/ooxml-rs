# PR #963 レビュー（Opus, round 3）

対象: test/docxjs-harness @ c29fa07aac900c8616f2fc4f462ae3f5071a25c6（round 2 以降の c29fa07a）

## 結論（先に）
round 2 の M1・m1・m2・n1・n2 は、挙動で確かめた範囲ではすべて直っている。
Normal・DefaultParagraphFont・TableNormal は 162 件の golden すべてに入り、round 2 の変異（Normal を 20pt・赤・中央揃えにする、TableNormal の左余白を 2000 にする）はどれも fail になる。
golden の変更は追加だけだった。ヘッダー・フッター、注、`rStyle`、表のセルの段落にも穴は無い。
残る穴は、番号の定義の `lvlJc` と `suff` が比べられないことだけ（下の m1）。いまの M1 のリストの demo はこれを指定していないので Minor とする。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。
  - golden: 7cf9c36d と HEAD の 182 ファイルを比べた。`styles_used` と `styles_based_on` を 1 つのスタイル集合にまとめると、旧版の値はすべて同じ値で残っている。消えたものと変わったものは 0 件で、変更は追加だけ（DefaultParagraphFont と Normal が `styles_based_on` から `styles_used` に移っただけ）。
    新しく入ったスタイルは TableNormal 162 件、Normal 80 件、ShadedGrid 1 件、TableGrid 1 件。
    skipped を除く 162 件のすべてに Normal・DefaultParagraphFont・TableNormal があり、M1 の 43 件もすべて含む。NoList は docx 9.21.0 が書かないので、どちらの側にも無い。
    run の `eff` の値は 1 つも変わっていない（docx.js の Normal には rPr が無い）。
  - 変異（wasm を再ビルドして scoreboard を `--keep` で回し、出力の .docx を書き換えて dump し、`compare` で golden と比べた。元の出力はどれも pass）:
    - Normal を 20pt・赤・中央揃えにする → `page-layout__landscape`（20 件）、`paragraphs__paragraph-spacing`（22 件）、`tables__percentage-width-table`（54 件）はすべて fail（`run.eff.color`、`run.eff.sz`）。
    - Normal に中央揃えだけを足す → `page-layout__landscape` が fail（`styles_used.Normal.pPr`）。
    - TableNormal の左余白を 108 から 2000 にする → `tables__percentage-width-table` が fail（`body.1.eff.tblCellMar._.left.w` ほか 12 件）。
    - DefaultParagraphFont に `w:b` を足す → `text__japanese` が fail（`run.eff.b`）。
  - 同じ種類の穴を探した（下の m1 以外はどれも fail になる）:
    - ヘッダー・フッター: `headers-and-footers__continuous-header` の header.xml・header1.xml の文字を変える → fail（`sections.0.header…`、`first_header…`）。footer1.xml の段落に jc を足す → fail。
    - 注: `footnotes-and-endnotes__endnotes` の文末脚注の文字を変える、段落に jc を足す → どちらも fail（`endnotes.2…`）。
    - `rStyle` で使う文字スタイル: EndnoteReference の vertAlign を superscript から subscript にする → fail（`styles_used` と参照の run の `eff.vertAlign`、11 件）。
    - 表のセルの段落: `tables__percentage-width-table` で、セルの段落に jc を足す、run に `w:b` を足す → どちらも fail。
    - 番号の定義: 下の m1。
- m1: 解消。各 entry は contract のパスを持ち、6 件のパスはどれも実在の contract のキーを指す（`lists-with-their-own-definitions` だけが値の形なので None）。
  contract の `TextRun` に `style` を足したコピーで `classify.py --check` を回すと、rc=1 になり `styles__character-styles` の名前が出る。元の contract では rc=0。
- m2: 解消。#965 が open で、ADR の note にも書かれている。比較は大文字と小文字を区別しないので、scoreboard には影響しない。
- n1: 解消。`HEX.test(v)` の条件を外すと、`harness.test.mjs` が 1 件落ちる（11 pass / 1 fail）。
- n2: 解消（コメントで理由を書いた）。
- 表の差の二重計上（作者の申告）: 表示だけの問題。`runOne` の pass/fail は `diffs.length` が 0 かどうかだけで決まり、件数は scoreboard の「N difference(s), M path(s)」の文言にしか使われない。
  `withoutExtraEmptyParagraph` は body 全体の JSON を比べるので、`eff` が両側に増えても判定は変わらない。
  M1 の pass 数は 23/43 のままで、状態が変わった demo は無い。run の `props` と `eff` の二重計上は、round 1 から同じ。

## Findings

### m1（Minor）: 番号の定義の `lvlJc` と `suff` が dump に入らず、変えても pass のまま
- 根拠: `Ctx.num` が使う段の定義から取るのは `numFmt`・`lvlText`・`start`・`startOverride`・`pPr`・`rPr` だけ。
  contract には `numbering.config[].levels[].alignment`（`w:lvlJc`）がある。
  プローブ: `lists__multi-level-number-text` と `lists__numbering-instances-and-starting-number` の出力で、numbering.xml の `w:lvlJc` をすべて `right` にする → 2 件とも pass のまま。
  ilvl 0 の段すべてに `<w:suff w:val="nothing"/>` を足す → これも 2 件とも pass のまま。
  いまの M1 のリストの demo は `alignment` を指定していない。`alignment` を使う demo（`numbered-lists`、`numbering-and-bullet-points` など）は later なので、現時点の M1 の結果は隠れていない。
  ただし、それらが M1 に移ったときに、`alignment` の実装の誤りを検出できない。
  ADR の note の「Not compared: … numbering definitions that no paragraph uses」は、使われている定義は比べていると読めるが、実際には一部しか比べていない。
- 修正案: `num()` で段全体を `props(lvl[0])` として入れる（`lvlJc`・`suff`・`lvlRestart`・`isLgl` を含む）。すぐに直さない場合は、note に「段は numFmt・lvlText・start・pPr・rPr だけを比べる」と書き、follow-up にする。

### nit
- n1: `check_usage_table` は `c[p[0]].get(p[1], [])` で読むため、contract のクラスや入れ子のキーの名前が変わると、何も言わずに素通りする。`p[1] in c[p[0]]` を assert する。
- n2: `w:tblStyle` を集めるのは `d.element.body` の中だけなので、ヘッダー・フッター・注の表のスタイルは `styles_used` に入らない（表の `eff` の tblPr は入る）。
  該当するのは refused の `image-in-header-table-cell` と later の `tables-in-notes` だけなので、いまは影響が無い。`X(d.element.body, …)` の代わりに、各 part の要素を見る。

## CI と衝突
- CI run 53104732276 と 53104732318（c29fa07a）: 全ジョブ pass。`DOCX docx-JS harness and scoreboard (ADR-0038)`、Rust の test/clippy/codegen、Python binding、libreoffice を含む。
- 手元（wasm を再ビルドし、python-docx 1.2.0、lxml 6.1.3）: `harness.test.mjs` は 12/12 pass。`scoreboard.mjs --check` は rc=0。`classify.py --check` は rc=0。
- main: HEAD は origin/main をすべて含んでいる（遅れ 0 件）。`git merge-tree` で衝突は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
