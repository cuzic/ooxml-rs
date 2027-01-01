# PR #956 レビュー（Opus, round 1）

対象: test/docxjs-vendor-demos @ e30928e15f4dc4b588d79403501f489881dd614b

## 結論（先に）
ライセンス表示、安全性、正規化、画像の差し替え、golden の再現性は問題ない。9 デモを S1 サンドボックスで 2 回ずつ実行し、どれも committed golden と一致した。
ただし `getting-started/cv.ts` には実在の個人情報がそのまま入っている。上流作者の携帯電話番号に加え、第三者（推薦者）の氏名、勤務先メールアドレス、住所がある。
main はリベースも force-push もしない方針なので、一度マージすると履歴から消せない。このため Major とする。
converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: `getting-started/cv.ts` が実在の個人の連絡先を再配布する
- 根拠: `upstream/demo/getting-started/cv.ts`
  - 6 行: `PHONE_NUMBER = "07534563401"`（英国の携帯番号の形式）
  - 7 行: `https://www.linkedin.com/in/dolan1`（上流作者）
  - 227 行: 推薦者として、第三者の実名、UCL の役職、所属部署の住所、`@ucl.ac.uk` のメールアドレス
  - ファイル全体が作者本人の職歴（勤務先名・学歴）になっている
  - `EMAIL = "docx@com"` は架空のもの
  - 上流では公開済みの情報だが、このハーネスのテスト価値には関係しない。文字列を差し替えても、同じデモを上流とこのライブラリの両方で実行して比べるので、比較は成り立つ
  - 履歴を書き換えない運用なので、マージ後には取り消せない
- 全デモの走査（メールアドレス・電話番号の正規表現と、author/creator の値）: ほかは `jane@example.com`、"Jane Doe"、"Firstname Lastname"、`03-1234-5678`（fit-text）など、明らかな架空の値だけ
  - `KaushanScript-OFL.txt` 内の作者メールは OFL の著作権表示なので、そのまま残す
- 修正案:
  - `vendor-upstream.sh` で、画像と同じように次を架空の値に置き換える（`example.com`、`00000 000000`、"Referee Name, Example University, referee@example.com" など）
    - 電話番号
    - プロフィール URL
    - 推薦者の行（227 行）
  - 置き換えた内容を `NOTICE` の Edits と `replacements.txt` に記録する
  - `getting-started__cv.json` をサンドボックスで再生成する
  - 職歴の社名・学校名は任意（作者本人が公開したデモ本文で、連絡先ではない）

### m1（Minor）: 分類器の誤判定で、M1 が 1 件と M2 が 1 件、later に落ちている
- 根拠: S1 の草案で M1 だったデモのうち、later に移ったのは 26 件。
  - 分類器の誤判定は 1 件だけ: `tables__keep-merged-rows-together`
    - 理由は `option items` だけ
    - `items` は `src/math/math-brackets.ts` と `src/layout/`、`src/text-layout/` で宣言されている名前で、デモのデータのキーと一致しただけ
  - 残り 25 件は、契約に本当に無い機能
    - 脚注・文末脚注
    - `AlignmentType.START`/`THAI_DISTRIBUTE`（`enumValuesNotInPlan`）
    - `tooltip`、`defaultTabStop`、`textDirection`/`TextDirection`、`contextualSpacing`
    - `emphasisMark`/`scale`/`vanish`、`tableStyles`
    - `font.theme`（`text__chinese`。契約の `TextRun.font` は ascii/hAnsi/eastAsia/cs のみ）
    - `fitText`（`group` も誤って一致しているが、`fitText` だけで later になる）
    - RTL、`emboss`/`imprint`、`wordWrap`、`theme`
  - M1 以外では、`templates__table-rows` が `items` だけの理由で later になっている。本来は M2
  - asset で skip された 3 件（`field-trip-form` の `city`/`state`、`keep-original-styles` と `patches-from-data` の `fields`）も本来は M2
    - 試しに `load_upstream` から `layout|charts|bibliography|html|editor|text-layout` を外すと、この 3 件は M2 に移る
    - `items` の誤判定は `math` も外すと消える
  - 誤判定は、スコアボードの分母を小さくする方向（安全側）に出ている。分母に使うには、M1 を 1 件（約 2%）取りこぼす程度で、実用になる
- 修正案: 次のどちらかにして、上の 2 件と 3 件を正しく分類させる。
  - `load_upstream` で、later / not planned のエントリのソース（math, charts, layout, text-layout, bibliography, html, editor）を option 名の集合から外す
  - 誤判定の上書き表を置く
  - ハーネスの PR で行ってよい

### m2（Minor）: `classification.json` が契約の変更に追従しているかを確かめる仕組みが無い
- 根拠: open PR #938（du11）は契約に脚注を加える。マージされると、footnotes のために later になっている 5〜6 件が M1 に戻る。
  しかし `classification.json` を再生成しているかを検査するものが無い。ADR note には「the list changes with the contract」とだけ書いてある。
- 修正案: ハーネスの PR で、CI が `classify.py` の出力と committed ファイルを比べる（`codegen --check` と同じ形）。

### m3（Minor）: Crimson Text（4 ファイル、445 KB）はどのデモも使っていない
- 根拠: `grep -rn Crimson upstream/demo --include=*.ts` は 0 件。フォントを読むのは次の 3 件だけ。
  - `layout/fonts-from-files` と `layout/embedded-fonts`: Kaushan
  - `text/custom-fonts*`: Pacifico
  - `KaushanScript-OFL.txt` の生成は `$SRC/demo/assets/CrimsonText-OFL.txt` から読むので、vendored の Crimson が無くても動く
- 修正案: rsync に `--exclude='/assets/CrimsonText-*'` を加え、NOTICE と ADR note の Fonts を Kaushan だけにする。

### nit
- n1: PR 本文と ADR note に「28 draft-M1 demos are later」とあるが、実際は 26（70 − 26 + 4 = 48）。
- n2: `parrots.bmp` は 24bit 無圧縮で 1.1 MB あり、このディレクトリで最大のファイル。8bit パレットの BMP にすれば、同じ形式と画素数のまま約 1/3 になる（任意）。

## 確認したこと（問題なし）
- **ライセンス**
  - `LICENSE` は上流の MIT をそのままコピーしている
  - `NOTICE` には出所（tag、commit、tarball の sha256）、除外したファイル、編集内容が書いてあり、正確
  - `KaushanScript-OFL.txt` の著作権 3 行は、フォントの name table の ID 0 と一字一句一致する。ID 13 は OFL 1.1 を宣言している。その後に OFL 1.1 の全文が続くので、OFL の「著作権表示とライセンスを添付する」という条件を満たす
  - Pacifico の name table は ID 0 が "All rights reserved" で、ID 13/14（ライセンス）が無い。このファイル単体ではライセンスを確認できないので、除外は妥当。外したことで `text/custom-fonts*` が 2 件 skip になる
- **安全性**
  - import 元は `fs`、`docx`、`docx/*` だけ
  - `child_process`、`eval`、`new Function`、`fetch`、`process.env`/`argv`/`exit` は 0 件
  - 書き込みは cwd の `My Document.docx`（177 件の writeFileSync と 3 件の createWriteStream）と `.docm`（2 件）だけ
  - `.docm`、`.bin`、`.docx`、`.dotx`、`.xlsx`、`.wav` はツリーに無い（`git ls-files`）
  - macros のデモはソースだけを vendor している
- **golden の再現性**
  - tarball の `src/` と vendored の `demo/` を使い、依存を npm キャッシュからオフラインで同じ版に入れた
  - 実行環境: `node:26-slim` `sha256:a74d6378…`、`--network none --read-only`、ソースを読み取り専用でマウント、`tools/heavy.sh` 経由
  - 9 デモを 2 回ずつ実行した: charts/charts、comments/comment-replies、getting-started/cv、html/editors、images/base64-images、layout/embedded-fonts、layout/fonts-from-files、signature-lines、watermarks/image-watermark
  - 結果: すべて exit 0。2 回の実行で dump が一致し、committed golden とも一致した
  - 正規化後のバイト列が 2 回で違ったのは、フォントを埋め込む 2 件だけ。原因は、既知の難読化フォント（ランダムな fontKey）。dump はフォントを含まないので、golden には影響しない
- **正規化の残り**
  - golden に残る日付は `2000-01-01T00:00:00Z`（23 件）だけ
  - GUID、nanoid 形式の rId、21 文字の id は 0 件
- **画像**
  - golden に現れる sha256 は 8 種類。どれも vendored の生成画像か、base64 で埋め込む差し替え画像に対応する
  - 上流の元画像のハッシュは 1 件も無い
  - base64 の差し替え画像は、3 デモとも同じハッシュ `1163d12b…`
- **サイズ**
  - 399 ファイル、+286k 行
  - golden: 5.5 MB（gzip で 170 KB）
  - upstream: 3.2 MB（gzip で 620 KB。BMP 1.1 MB とフォント 655 KB を含む）
  - 画像とフォント以外のバイナリは無い
- **干渉**: #938 が `docs/adr/0038` と契約を変更する。ADR は末尾への追記同士で、テキストの衝突は無い（m2 を参照）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）
