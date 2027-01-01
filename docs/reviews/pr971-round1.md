# PR #971 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m1-images @ 717e78148b6a34bb4598398bdb1b09bed69b0df3

## 結論（先に）
Blocker と Major は見つからなかった。transparency と番号付き箇条書きは、pptxgenjs@4.0.1 を実際に動かした出力と dump が一致した。
known の 4 件は描画を変えず、既定値以外の値では fail する。M1 10/10 は手元でも再現した。
Minor は 2 件ある。`empty-text-body` の条件が dump.py の読む bodyPr の項目にしか効かないことと、`demo_image` 03 に記録の無い差（`a:fillRect`）が 1 つ残ることで、どちらも follow-up でよい。
converged: yes。

## 前ラウンドの解消状況
round 1 なので無し。PR #964 round 2 の m1（dump.py が箇条書きの size/font と join を読まない）は、この PR で解消した。手で書き換えた出力でも、差として出ることを確かめた。

## 確かめたこと
- **ハーネス**: `packages/pptx/build.sh` でビルドした。`harness.test.mjs` は 5/5 が pass（PYTHON に python-pptx 1.0.2 を指定）。`scoreboard.mjs --check` は `M1 10/10, all 10/81`。
- **上流との直接比較（重点 2）**: 同じ呼び出しを両方のライブラリで実行し、dump.py で比べたところ、差は 0 件だった。呼び出しは次のとおり。
  - `transparency` 100 / 33.3333 / 0.0001 / 99.9995 / 1、SVG に 25
  - 番号付き箇条書き 2 種（startAt 3、indentLevel 1 を含む）と文字の箇条書き
  - outer shadow 付きの rect、inner shadow 付きの画像、罫線付きの表
  - `alphaMod` は両側とも `[0, 66667, 100000, 1, 99000, 75000]`。SVG では上流と同じく `a:extLst` の前に置かれる（wasm の `picture_alpha_is_written` でも確認）。
- **範囲外の拒否（§5）**: 上流の型注釈は 0〜100 の `number`（`src/core-interfaces.ts:562-569`）。これに合わせて、-1、100.5、`'50'`、NaN、Infinity、true は呼び出し時に `INVALID_VALUE` になり、何も記録しない。これは model テストで確認した。plan の `alpha` は、範囲外が `ValueOutOfRange`、文字列が `InvalidPlan`、picture 以外が `InvalidPlan` になる。
- **known の値の条件（重点 1）**:
  - `equivalent` は `up === upstream && ours === ours` のときだけ差を消す。単体テストで、次の場合は fail することを確かめた。
    - shadow: sx 50000、ky -60000、ours 側が sx 90000
    - join: bevel や miter
    - 形の線の join
  - 上流の XML を手で書き換えた場合（sx、ky、`a:round` から `a:bevel`）も、差として出る。
  - shadow の sx/sy=100000 と kx/ky=0 は、`CT_OuterShadowEffect` の既定値。
  - 表のセルの辺は 1 本の直線なので、join は描画に関わらない。
- **空の text body（重点 1）**:
  - LibreOffice（trixie の impress、headless、docker でネットワーク無し）で確かめた。上流の rect（txBody 無し）と、それに `<a:bodyPr/><a:lstStyle/><a:p/>` を足したものは、PNG が同じハッシュになった。
  - UNO で `String` を入れてテキストを編集した場合も、両者は同じ値になった。
    - `TextVerticalAdjust=TOP`、`TextHorizontalAdjust=BLOCK`、挿入（inset）250/125、`ParaAdjust`、`CharHeight`
    - 保存した pptx の txBody もバイト単位で同じ。
  - 編集後の画面の描画だけは、文字が 2px ほど下にずれた（540px 高の PNG）。保存結果が同じなので、LO の画面上だけの差と判断した。
  - python-pptx 1.0.2 で読むと、両方とも `has_text_frame=True`、`text=''`、段落 1、`auto_size`/`vertical_anchor`/`word_wrap` は None で同じ。`text_frame.text = 'x'` を書くと、どちらも `<a:bodyPr/>` を持つ txBody になる。python-pptx 自身が空の body を作るので、ours の形はそれと同じ。
  - PowerPoint では確かめていない（VM は使わなかった）。
- **公開 API（重点 3）**:
  - ADR-0012 に note がある（`PictureOptions::alpha` と `BulletSpec::AutoNumber { font, size }`、壊れる書き方も書いてある）。
  - workspace は 0.1.0 で、公開していない。構築している箇所は、ooxml-pptx の中、tests、wasm だけ（grep で確認）。bindings/python は使っていない。
  - `font: None, size: None` の AutoNumber の一致判定と書き込みは、変更前と同じ。どちらも buFont/buSz* が無いことを要求し、すべて消してから書く。
  - 拒否（alpha -1 と 100001、buSzPct 20%）は byte-identical のテストがある。
  - `dml::AlphaModulationFixed` は allowlist（`codegen/allowlist/dml.toml`）から生成され、`codegen/report.txt` にも載っている。手で直した跡は無い。`codegen --check` は CI の Rust ジョブが走行中。
- **マージコミット（重点 5）**: `git show --remerge-diff 717e7814` を確かめた。
  - ADR-0037 は、main の unit B の note をそのまま残し、その後ろに unit C を足している。二重にも欠落にもなっていない。
  - `harness.test.mjs` は、両側の assert（txBox の assert を含む）を残している。
  - スコアボードは作り直しで、`--check` が通る。
  - `git diff 843586ec 717e7814` はこの PR の 23 ファイルだけ。
- **他の open PR**: 同じファイルや生成物に触る PR は無い。

## Findings

### m1（Minor）: `empty-text-body` は dump.py が読まない bodyPr の項目を見ずに body を消す
- 根拠:
  - `keep/ours-demo_image.pptx` の slide3 で、空の body の 1 つを `<a:bodyPr rot="5400000" numCol="2" vertOverflow="clip"><a:prstTxWarp prst="textArchUp">…</a:bodyPr><a:lstStyle/><a:p/>` に書き換えた。上流と比べると、差は 0 件だった。
  - 原因: `body_pr_of` が読むのは anchor、anchorCtr、insets、wrap、vert、autofit だけ。`dropEmptyTextBody` はその JSON を比べる。
  - known の理由の「another bodyPr still fails」は、dump した項目についてしか成り立たない。
  - いまの ours は空の `<a:bodyPr/>` しか書かないので、実害は無い。ただ、上流が body を書かない shape で ours の bodyPr が変わると、後から入力する文字の描画が変わる。それを harness が見逃す。
- 修正案: dump.py の bodyPr に、読まない属性と子要素の名前（例: `"other": [...]`）を足す。`empty-text-body` の `bodyPr` は、それが空のときだけ一致するようにする。

### m2（Minor）: `demo_image` 03 に、比較からも known からも漏れた差がある（`a:stretch` の `a:fillRect`）
- 根拠:
  - slide3 の sizing（contain、cover、crop）を使う 3 枚の画像で、上流は `<a:srcRect …/><a:stretch/>`、ours は `<a:stretch><a:fillRect/></a:stretch>` を書く（`src/gen-xml.ts` の sizing の分岐）。
  - dump.py が読むのは `stretch` の有無だけで、`not-dumped` にも無い。
  - 03 はこの PR で M1 の pass になったので、この差は記録されないまま 10/10 に含まれている。
  - fillRect が無い stretch は、枠全体を埋める扱いになるはずなので、描画は同じと考える。ただし実機では確かめていない。
- 修正案: dump.py で fillRect を読み、上流 null / ours `{l,t,r,b}` を 0 の `equivalent` として known に足す。理由と上流の行を付ける。あるいは `not-dumped` として記録する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
