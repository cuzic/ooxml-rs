# PR #963 レビュー（Opus, round 1）

対象: test/docxjs-harness @ d9b5ee99433802ef4e5fb178dd3c89c638247898（f0bf444e + `--check` の差分表示）。
レビュー中に push された b867f4f6（M1 の修正）も確認した。

## 結論（先に）
ハーネスの骨格（demo ごとの別プロセス、permission model、golden との比較、`--check`）は動いている。
同じ入力で 2 回回すと同じ結果になり、wasm 出力の変化も golden の書き換えも `--check` が拾う（下の変異 1・2）。
ただし次の 3 点で、pass や `--check` の結果をまだ信用できない。
(1) コミットされた scoreboard に作者の worktree の絶対パスが 53 行入っている。そのため `--check` が環境に依存し、CI の `docx-docxjs` は 2 コミットとも落ちている。
(2) `TRAILING_EMPTY_PARAGRAPH` の適用範囲が広すぎる。本文のどこに空段落が 1 つ余分に入っても pass になる。
(3) dump がスタイル定義と settings を比べない。スタイルの網掛けを落とす変異を入れても `styles__paragraph-style-with-shading-and-borders` は pass のまま。
converged: no。(1) は b867f4f6 で直っていることを確かめた（scoreboard に絶対パスが 0 行、手元の `--check` が rc=0、CI の `docx-docxjs` が pass）。
(2) と (3) が残る。

## 前ラウンドの解消状況
round 1 なので対象なし。#956 の m1/m2（classifier）はこの PR で直っている。下の「分類の判定」を参照。

## Findings

### M1（Major, b867f4f6 で解消済み）: scoreboard に絶対パスが入り、`--check` が環境依存で CI が赤
- 解消の確認: b867f4f6 で、メッセージ中のリポジトリルート、scratch、run のパスを `<repo>`/`<scratch>`/`<run>` に置き換えている。
  scoreboard 中の `/home/` は 0 行、手元の `--check` は rc=0、CI run 53098667111 の `docx-docxjs` は pass。
  パスが漏れないことを確かめるテストは付いていない（任意。置き換えを消すと `--check` が CI で落ちるので、そこで気づける）。
- 根拠: `docs/compat/docxjs-scoreboard.md` の 53 行（`charts__*`、`math__*`、`shapes__*` などの `ERR_MODULE_NOT_FOUND` の行）に
  `imported from /home/…/ooxml-rs/.worktrees/du14b2/packages` が入っている。`reason()` が `r.message` を 90 文字で切るので、
  切り口までにパスが残る。別の clone で `scoreboard.mjs --check` を 2 回回すと、どちらもこの 53 行だけが違って失敗した。
  CI も同じ原因で落ちている。run 53097844855（f0bf444e）と run 53098294588（d9b5ee99）のどちらも `docx-docxjs` が failure で、
  d9b5ee99 が出した差分 54 行は、53 行がすべて `/home/runner/…` のパス、残りの 1 行は「out of date」のメッセージだった。
  パスの行以外は、CI とこちらの手元で生成した結果が作者のコミットと一致する（M1 18/51、全体 20/182）。
  AGENTS.md の「コミットにマシン固有の情報（絶対パス）を入れない」にも反する。
- 修正案: `run-demo.mjs` か `reason()` で、メッセージ中のリポジトリルートを `<repo>` に置き換えてから scoreboard を再生成する。
  `ERR_MODULE_NOT_FOUND` は `Cannot find package 'docx/…'` だけを残して `imported from …` を落とすのでもよい。
  パスを含むメッセージが scoreboard に出ないことを確かめるテストを 1 つ付ける。

### M2（Major）: `TRAILING_EMPTY_PARAGRAPH` が本文のどの位置の空段落にも適用される（pass の偽陽性）
- 根拠: `withoutExtraEmptyParagraph` は、取り除くと本文が一致する最初の空段落を、位置を問わずに取り除く。
  known-differences.json の 2 つの entry が認めているのは、本文の末尾の表の直後にある空段落と、段落の無い最後のセクションに置く空段落だけ。
  どちらも本文末尾の sectPr の直前に来る。プローブ（`compare` を直接呼んだ）:
  - `[p(a), p(b), sectPr]` と `[p(a), p(), p(b), sectPr]` → `{"diffs":[],"applied":["TRAILING_EMPTY_PARAGRAPH"]}`
  - 空段落を先頭に入れた場合も同じく pass。表が無い本文の末尾に入れた場合も pass。
  いまの scoreboard にこの適用で pass になった demo は無い（「known difference applied」の行は 0）。
  だから今のスコアは正しいが、段落が二重に出るような退行が起きても pass として数えられてしまう。
  関数の上のコメントは REUSED_PARAGRAPH_SECTION_BREAK も挙げているが、その entry は「ours が段落を書かない」側の差で、この関数は扱っていない。
- 修正案: 取り除く対象を、本文の最後の要素（body の sectPr）の直前の空段落に限る。そのうえで、直前の要素が `tbl` であるか、
  直前の段落が sectPr を持つ（段落の無い最後のセクション）ことを条件にする。
  本文の途中と先頭の空段落が fail になるテストを `harness.test.mjs` に足す。コメントから REUSED_PARAGRAPH_SECTION_BREAK を外す。

### M3（Major）: スタイル定義と settings を比べないため、そのスタイルや設定が主題の demo の pass が何も確かめていない
- 根拠（変異）: `src/docxjs/normalize.mjs:391` を `if (false && o.shading)` にした（段落の網掛けを書かない）。
  出力の `styles.xml` を見ると、`withSingleBlackBordersAndYellowShading` の `w:pPr` から `w:shd` が消えていた。
  それでも `styles__paragraph-style-with-shading-and-borders` は pass のままだった。
  dump.py の `styles_used` は使われたスタイルの name と type しか持たないので、golden にも shading や border は出てこない。
  settings.xml も dump しないため、`headers-and-footers__odd-and-even-headers-and-footers` では
  `w:evenAndOddHeaders` を落としても pass になる。偶数ページのヘッダーの中身は比べるが、それを有効にする設定は比べていない。
  M1 の pass 18 件のうち少なくともこの 2 件は、その demo の主題を確かめていない。
- 修正案: 次の (a)(b) のどちらかを owner が選ぶ。
  (a) dump.py を広げ、`styles_used` に各スタイルの `pPr`/`rPr`（`props()`）と basedOn を入れる。
  settings からは evenAndOddHeaders、titlePg 相当、defaultTabStop を入れる。そのうえで golden を S1 の sandbox で作り直す
  （upstream の .docx はコミットされていないので、作り直しには sandbox での再実行が要る）。
  (b) 当面は scoreboard の冒頭に「比べないもの（スタイル定義、docDefaults の pPr、settings）」を書く。
  この 2 件は `pass (style definitions / settings not compared)` のように区別して、(a) を follow-up の Issue にする。
  どちらを選んでも、ADR の note に比較の範囲を書く。

### m1（Minor）: タイムアウトが効かない demo がありうる（SIGTERM を無視された場合）
- 根拠: `execFile` の `timeout` は SIGTERM を送るだけ。子が `process.on('SIGTERM', () => {})` と `setInterval` で居座ると、
  親の await がいつまでも返らない。同じ形のプローブで、6 秒たっても戻らないことを確かめた。
  `docx-docxjs` ジョブには `timeout-minutes` も無いので、CI の既定の 360 分まで止まる。
  python の dump も時間の上限なしで呼んでいる。
- 修正案: `killSignal: 'SIGKILL'` を付け、ジョブに `timeout-minutes: 20` を足す。dump の呼び出しにも `timeout` を付ける。

### m2（Minor）: classifier がオプション名だけを見るため、M1 の拒否 10 件のうち 8 件は contract の外の使い方をしている（M1 の分母が大きすぎる）
- 根拠: 下の「10 件の拒否の仕分け」を参照。`wrapText` は shorthand property（`{ children, wrapText }`）なので、
  `key:` だけを探す正規表現が見落とす。ここは名前だけで照合するという既知の制約とは別の穴で、直せる。
  `underline.color`、`font.name`、`TextRun.style` では、別のオブジェクトの同じ名前のオプション（`color`、`name`、`style`）が contract にあるので、M1 のままになる。
  `FootnoteReferenceRun({ children })` と `numbering: { reference: <object> }` は、値の形（オブジェクト）が contract の外にある。
- 修正案: shorthand property を拾う（`{` または `,` の直後にある識別子で、その後が `,` か `}` のもの）。
  scoreboard か ADR の note に、M1 の分母には classifier の誤分類（名前だけの照合）が含まれることを書く。
  オブジェクトごとの照合は follow-up に回す。

### m3（Minor）: demo から他プロセスへシグナルを送れる（permission model の範囲外）
- 根拠: 同じ flag で `run-demo.mjs` にプローブを入れて確かめた。
  拒否されたもの: `/etc/passwd` とリポジトリルートの読み取り、golden と `/tmp` への書き込み、symlink の作成、fetch、net、dgram、dns、
  child_process、Worker、`process.binding`、`process.dlopen`、inspector、WASI。
  通ったもの: cwd への書き込み、golden の読み取り（これは想定どおり）、そして `process.kill(process.ppid, 0)`。
  シグナルは permission model の対象外なので、demo は同じユーザーのどのプロセスにも kill を送れる。手元では他のエージェントのプロセスも含む。
  env は PATH と HOME だけが渡っている。
- 修正案: vendored demo はレビュー済みのデータなので、今は ADR の note にこの残りのリスクを書けば足りる。
  手元でも CI と同等に隔離したいときは、`systemd-run --user --scope`（あるいは PID namespace）で包む。

### nit
- n1: ADR note の「it does not turn either into a pass」は、`TRAILING_EMPTY_PARAGRAPH` を適用すると pass になる実装と矛盾する。
  「拒否は pass にしない」の意味だと思われるので、そう書き直す。
- n2: `EXCLUDED` は、片方に `id` が無い場合（r:id の欠落）も差分として数えない。両方が文字列のときだけ除外するのが安全。
- n3: `ci.sh` の pip は python-docx だけを固定していて、lxml と typing_extensions は固定されていない（CI では lxml 6.2.1 が入った）。
  dump の結果は lxml の版に依存しうるので、`lxml==` も固定する。
- n4: ジョブは add-only で既存のジョブに触れていない。トリガーは `docx-package`（`*docx`、`crates/ooxml-docx-wasm/**`、`packages/docx/**`、ci.yml）で妥当。
  secrets は使っていない。

## 変異と決定性（確認したこと）
- 決定性: 別の clone で `scoreboard.mjs --check --keep` を 2 回回すと、2 回の生成結果はバイト単位で同一だった。コミットされた版との差は M1 のパスの行だけ。
- 変異 1（wasm/JS の出力）: `normalize.mjs:280` の spacing before/after に +1 をした。M1 の pass が 18 から 16 に減り（paragraph-spacing と continuous-header）、
  endnotes と new-headers-in-new-section も差分の数が増えた。`--check` は失敗した。
- 変異 2（golden）: `golden/paragraphs__page-break-before.json` の "page" を "Page" にした。pass が fail になり、`--check` は失敗した。
- 変異 3（比較の穴）: 上の M3。
- rId の除外: continuous-header では、除外した差分は header/footerReference の `id` の 4 件だけだった（type と中身は比べている）。
- `upstream-names.json`: `classify.py --extract ~/ref/docx-9.21.0/src` の出力とバイト単位で一致した（upstream の src は読んだだけで、実行していない）。

## 分類の判定
- m1 の修正（名前が later / not-planned の entry でだけ宣言されている場合は数えない）は正しい。
  そうしたオプションを使う demo は、その entry からクラスを import しているか、contract に無いクラスを `new` しているので、別の理由で later になる。
  抽出では entry のディレクトリ（`src/charts` など）の直下で判定している。`src/file` など他の場所でも宣言されている名前は、これまでどおり数えている。
- M2 に移った 3 件は正しい。`templates__field-trip-form` の `city`/`state` は patch のキー（プレースホルダー名）、
  `keep-original-styles` と `patches-from-data` の `fields` は関数の引数名で、いずれもオプションではない。M1 は変わらない。

## follow-up への入力（この PR への指摘ではない）

### M1 の拒否 10 件の仕分け
| demo | 拒否 | 仕分け | 作業量の目安 |
| --- | --- | --- | --- |
| footnotes-and-endnotes__notes-with-their-content, __tables-in-notes | `FootnoteReferenceRun.id` / `EndnoteReferenceRun.id` | classifier の誤り: `new FootnoteReferenceRun({ children })`（中身を持つ note。contract は位置引数の id だけ） | 中: note を集めて id を振る。du11 の「1 つの note に 1 つの参照」とは両立する |
| images__image-in-header-table-cell, __image-in-merged-table-cell | `Table.rows[n].children` INVALID_VALUE | contract の範囲内での実装の穴。画像は関係ない。行ごとのセル数が違う表（4,2,2,2）と、rowSpan の継続セルを足すと 5 列になる行を、`normalize.mjs:1172` の `col === count` が拒否している。upstream はそのまま凸凹の表を書く | 中〜大: 凸凹の表を許す（gridCol の数と tc の数が違う）。ooxml-docx の表モデル側の判断が要るので、owner に聞く。拒否を続けるなら known-differences に入れる |
| lists__lists-with-their-own-definitions | `Paragraph.numbering.reference` | classifier の誤り: reference が文字列ではなくオブジェクト（定義を持つ番号付け） | 中: 段落が持つ定義を集めて numbering config に入れる（オブジェクトが同じなら 1 つにまとめる） |
| styles__character-styles | `TextRun.style` | classifier の誤り（`style` は Paragraph のオプションとして contract にある） | 小: rStyle を書く。characterStyles は contract にある |
| styles__default-and-paragraph-styles, styles__paragraph-styles | `*.run.underline.color` | classifier の誤り（`color` は別の場所で contract にある） | 小: `w:u/@w:color` を書く。TextRun.underline と styles.run.underline の両方 |
| tables__cell-text-that-doesnt-wrap | `TableCell.wrapText` | classifier の誤り（shorthand property。m2 を参照） | 小: `tcPr/noWrap` を書く |
| text__highlighting-text | `TextRun.font.name` | classifier の誤り（`name` はスタイルのオプションとして contract にある） | 小: `font: { name }` を rFonts の 4 つの属性に展開する |

まとめると、classifier の誤りが 8 件（うち作業量が小のものが 5 件、中が 3 件）、contract の範囲内での実装の穴が 2 件（凸凹の表）。
known-differences で説明できるものは 0 件で、作者の報告と一致する。

### fail 23 件について（作者の分類への補足）
- 「run `eff.b` upstream true, ours unset」の 4 件（basic-document、exporting x2、page-borders）は、太字の問題ではない。
  `new TextRun({ children: [new Tab(), "…"], bold: true })` の `Tab` が、書式の無い別の run に分かれている（ours は run が 4、upstream は 3）。
  本当の差（TextRun の children の中の Tab の扱い）。
- page-number-format と page-numbers、multiple-sections のヘッダーでは、ページ番号のフィールドの run の区切り方が違い、ours には中身の無い run が 1 つ多い。
  意味はほぼ同じだが、空の run は本当の差。

### known-difference の候補
- `tblBorders … space="0"`: XSD で `CT_Border/@w:space` は `default="0"`。スキーマの既定値なので意味は同じ。
  known-differences ではなく、比較側で CT_Border の space="0" を省略とみなす正規化にするか、ours が既定値を書かないようにする。
- `sectPr/type = nextPage`: `CT_SectType/@val` に XSD の既定値は無い。ただし仕様の本文では、`w:type` 要素が無いときは nextPage として扱う。
  python-docx の `sections.*.start` も両方 NEW_PAGE と読むので意味は同じ。要素ごと省略とみなす正規化が妥当。
- `cols equalWidth` の "false" と "0"、`sep` の "true" と "1": どちらも ST_OnOff の字句の違いで、値は同じ。
  ST_OnOff の属性を正規化すればよい。
  absent と "1": XSD に既定値は無い。multiple-columns には `w:col` の子が無いので、どちらにしても等幅になり、この demo では意味が同じ。
  一般の規則にするなら、`w:col` の子が無い場合に限る。
- 色の大文字と小文字（`ff0000` と `FF0000`）: ST_HexColorRGB は hexBinary で、値の比較では大文字と小文字を区別しない。
  color の値を大文字にそろえる正規化で足りる。text__languages の差は 10 件すべてこれなので、正規化すれば pass になる。
- いずれも、ADR の除外リストに載っていない比較上の緩和になる。入れるなら ADR の note に書き、owner の判断を得る。
  known-differences.json（実装の振る舞いの差の理由を書く場所）ではなく、比較側の正規化として入れるのがよい。

M1 は完了していない（pass 18/51）。

## 判定
converged: no（Blocker 0 / Major 3（うち M1 は b867f4f6 で解消済み、未解消は M2・M3）/ Minor 3 / nit 4）
