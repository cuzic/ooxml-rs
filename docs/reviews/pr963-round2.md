# PR #963 レビュー（Opus, round 2）

対象: test/docxjs-harness @ c34999230c8616bf7dbf444ef03f0a47ee8bf049（round 1 以降の 7165b171、b89b950e、c3499923）

## 結論（先に）
round 1 の M2・M3 と Minor・nit は、挙動で確かめた範囲ではすべて直っている。スタイル、docDefaults、settings の変異はどれも fail になる。
golden の変更は新しいフィールドの追加だけで、除いた 8 件の demo もすべて本当に contract の外にある。
ただし M3 の範囲に穴が 1 つ残る。既定のスタイル（`w:default="1"` の Normal・TableNormal など）は、参照されない限り dump に入らない。
そのため、M1 の 43 件のうち 34 件では、本文全体の見た目を決める Normal を壊しても pass のままになる（下の M1）。
converged: no。

## 前ラウンドの解消状況
- M1（絶対パス）: round 1 で解消済み。scoreboard に `/home/` は 0 行。手元の `--check` は rc=0、CI の `docx-docxjs` も pass。
- M2: 解消。`compare` を直接呼ぶプローブで、空段落が本文の途中、先頭、表の無い末尾、表の前にある場合はすべて fail になった。
  pass になるのは、表の直後で body の sectPr の直前にある場合だけ。
  位置の条件（`ours.body[i - 1]?.t !== 'tbl'`）を消す変異を入れると、`harness.test.mjs` が落ちる。
- M3: 解消（範囲については下の M1 を参照）。
  - golden: 8673e8bf と HEAD の 182 ファイルを比べた。`styles_based_on`・`doc_defaults`・`settings` を除き、`styles_used` を各スタイルの name と type に戻すと、全ファイルで旧版と一致する（差は 0 件）。
    新しく増えたキーはこの 3 つだけで、変更のあった 162 ファイルはどれも行の追加だけ。
  - 変異（wasm の出力 .docx を書き換えて dump し、golden と `compare` した。元の出力はどれも pass）:
    - `text__japanese` の Heading1 の `w:color` を削除 → fail（`styles_used.Heading1.rPr.color` と run の eff）。
    - Normal の rFonts を Arial に変更 → fail（`styles_based_on.Normal`）。
    - docDefaults の rPrDefault に sz=40 を追加 → fail（`doc_defaults` と eff の 10 件）。
    - `odd-and-even-headers-and-footers` の `w:evenAndOddHeaders` を削除 → fail。
    - `landscape` の `defaultTabStop` を 720 から 360 に変更 → fail。
    - `styles__paragraph-style-with-shading-and-borders` は、いま `shd/@fill="auto"` の差で fail している。
      ours から `w:fill="auto"` を消すと pass になり、さらに `w:shd` を消すと fail になる（`styles_used.…pPr.shd`）。主題の網掛けを確かめている。
- 正規化: 広すぎるものは無かった。
  - 色: 対象は key が `color`/`fill` で、16 進 6 桁の値だけ。`auto` とテーマ色は変えない。
  - `space="0"`: `val` と同じオブジェクトにあるときだけ落とす。該当するのは CT_Border だけで、`cols/@space`（既定 720）には触れない。
  - `type` の nextPage: `{val: "nextPage"}` だけのオブジェクトを落とす。これは sectPr/type にしか現れない。
  - `equalWidth`: 無い場合に true とみなすのは、`w:col` の子が無いときだけ。`w:col` があれば、無いのと "1" は違いとして残る（テストあり）。
  - 変異で確かめた: `space` の `x === '0'` を外すと、テストが落ちる。
    HEX の条件を外しても（`auto` も大文字になる）テストは落ちないが、両側に同じ変換をかけるので、誤って pass にはならない（n1）。
- m1: 解消。`runGroup` はプロセスグループを作り、SIGKILL で止める。SIGTERM を無視して子を残すプローブも、テストで止まることを確かめた。
  dump の呼び出しは `timeout` と SIGKILL。ジョブには `timeout-minutes: 30` が付いた。
- m2: 解消。M1 から出た demo は 8 件だった（USAGE_OUTSIDE_CONTRACT の 7 件と、shorthand の `wrapText` の 1 件。51 − 8 = 43）。
  8 件とも contract か ADR に根拠があり、実装の穴を隠してはいない。
  - `TextRun` の contract に `style` は無い（ADR 908 行「TextRun has no `style` option yet」）。
  - `TextRun.underline` と `styles.run.underline` の contract は `type` だけ。`TextRun.font` は ascii/hAnsi/eastAsia/cs だけ。
    ADR 738 行は、`underline.color` と font の `name` を拒否する項目として挙げている。
  - `FootnoteReferenceRun`/`EndnoteReferenceRun` の contract は位置引数の id だけ（ADR 1146 行と 1164 行。`{ children }` は拒否）。
  - `lists-with-their-own-definitions` では、`reference: steps` の steps が定義オブジェクトになっている。
  - `TableCell` の contract に `wrapText` は無い。
  - 凸凹の表の 2 件（image-in-*-table-cell）は M1 に残り、refused と数えられている。これは規則どおり。
- m3: ADR の note に残りのリスクと、回避策（`systemd-run --user --scope`）が書かれた。
- n1〜n3: 解消（n1 は ADR の文言。n2 は、id が片側にしか無い場合を差分として数え、テストもある。n3 は `lxml==6.1.3` の固定）。

## Findings

### M1（Major）: 既定のスタイル（Normal・TableNormal・DefaultParagraphFont）は参照されない限り比べられず、M1 の 34/43 件で Normal を壊しても pass になる
- 根拠: `dump.py` の `used` に入るのは、`style` キー（pStyle・rStyle）で参照されたスタイルとその basedOn の連鎖だけ。
  pStyle の無い段落に適用される既定の段落スタイル（`w:default="1"` の Normal）は、その連鎖に現れない限り dump に入らない。
  `eff` も pStyle が None の段落では Normal を層に入れないので、run の値にも出てこない。
  表の既定スタイル（TableNormal の tblPr、セルの余白）は、表のある M1 の 10 件のどれでも比べていない。
  プローブ（wasm の出力の Normal に `sz=40`・`color=FF0000`・`jc=center` を足した。元の出力はどれも pass）:
  `page-layout__landscape`、`paragraphs__paragraph-spacing`、`tables__percentage-width-table` は pass のまま。
  ListParagraph が Normal を basedOn にしている `lists__multi-level-number-text` だけが fail になった。
  TableNormal の左余白を 108 から 2000 に変えても、`tables__percentage-width-table` は pass のままだった。
  M1 の golden 43 件のうち、Normal を持つのは 9 件、TableNormal を持つのは 0 件。
  ADR の note の「Not compared: styles nothing uses」は、既定のスタイルについては事実と違う。
  既定のスタイルは、スタイルの無いすべての段落と表に使われている。
  いまの pass が差を隠しているという証拠は無い（Normal を比べている 9 件は一致している）。
  問題は回帰を検出できないことで、round 1 の M3 と同じ種類の穴になる。
- 修正案: `used` に、`w:default` が `1` か `true` のスタイルを種類ごとに足す（paragraph、character、table、numbering）。
  `eff` では、pStyle が無いときは既定の段落スタイルを層に入れる。golden は S1 の sandbox で作り直す。
  すぐに作り直せない場合は、ADR の note と scoreboard の冒頭に「既定のスタイルは比べない」と書き、follow-up の Issue にする（owner の判断）。

### m1（Minor）: USAGE_OUTSIDE_CONTRACT は demo の id で手書きされており、contract が広がっても気づけない
- 根拠: 理由は文字列で書かれているだけで、`classify.py --check` はその理由がまだ成り立つか（例: `TextRun` の contract に `style` が無いままか）を確かめない。
  後の unit で `TextRun.style` や `underline.color` が contract に入っても、demo は黙って `later` のまま残り、M1 の分母が小さいままになる。
- 修正案: entry ごとに contract のパス（`TextRun`/`style`、`TextRun.underline`/`color` など）を持たせ、そのオプションが contract に現れたら `classify.py` を失敗させる。

### m2（Minor）: 色の大文字小文字の正規化で、ADR の「case kept」と実装の違いが見えなくなった
- 根拠: ADR 731 行は「Colours: … six hex digits … (case kept)」と書いている。
  一方、ours は `text__languages` の `color: "ff0000"` を `FF0000` と書き、スタイルの shading の `#fff000` を `FFF000` と書く。
  値としては同じなので、比較で揃えることは正しい。ただし ADR の記述と実装が合っていない。
- 修正案: ADR の文言を実装に合わせる（「大文字で書く」）か、実装が大文字小文字を保つようにする。どちらにするかを note に書く。

### nit
- n1: HEX の条件（`HEX.test(v)`）を外しても、テストは落ちない。`auto` と `AUTO` を同じと扱わないことを確かめるケースを 1 つ足す。
- n2: `classify.py` の `assert … or len(res) < 50` は、テスト用の抜け道になっている。コメントで理由を書くか、テストから demo のディレクトリを渡す形にする。

## CI と衝突
- CI run 53100642305（c3499923）: `DOCX docx-JS harness and scoreboard (ADR-0038)` は pass。
  ほかに pass したのは DOCX/PPTX/XLSX の package tests、PPTX harness、docx registry read-back、pptx T3 read-back。
  Rust の test/clippy/codegen、Python binding、XLSX browser、chunked readers、openpyxl、libreoffice は、レビューの時点では pending。
- 手元（wasm を再ビルドし、python-docx 1.2.0、lxml 6.1.3）: `harness.test.mjs` は 11/11 pass。`scoreboard.mjs --check` は rc=0（作者のコミットと一致）。
- main: HEAD は origin/main をすべて含んでおり、衝突は無い。du13 はまだ PR が無く、landed していない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）
