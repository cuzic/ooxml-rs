# PR #960 レビュー（Opus, round 2）

対象: test/docxjs-vendor-demos-2 @ f626b58f3a3ca9539fb5c2f90edbe0d60657b646
（#956 の round 1 を引き継ぐ。#956 は e30928e1 で閉じた）

## 結論（先に）
round 1 の M1（個人情報）は直っている。main からの 1 コミットの差分とツリー全体を調べ、旧 `cv.ts` の電話番号、プロフィール URL、個人サイト、推薦者の氏名・住所・メールアドレスは 0 件だった。
`vendor-upstream.sh` の置換は、旧版の `cv.ts` から同じバイト列を再現する。cv の golden も新しい値に合っている。
m3、n1、n2 も直っている。#956 からの変更は、これらの修正とその結果（golden の画像ハッシュ）だけ。
converged: yes（Minor 1 / nit 1）。#938 と ADR-0038 の末尾で衝突し、分類も変わる。後からマージする側が追従する（m1）。

## 前ラウンドの解消状況
- M1: 解消。
  - `git log -p origin/main..HEAD`（1 コミット）とツリー全体を走査した。旧 `cv.ts` から取り出した識別子 8 種は 0 件だった（電話番号の全体と部分、プロフィール ID、個人サイト、推薦者の行の全体と氏名）。
  - 推薦者の行に残る単語は、役職名、学部名、"University" などの一般語だけ。通りの名前は 0 件。
  - 英国の携帯番号の形式、`linkedin.com/in/`、`*.ac.uk`、`*.bio` も 0 件。
  - ツリーに残るメールアドレスは、`example.com` のものと、OFL の著作権表示にあるフォント作者のもの（round 1 で残すと判断済み）だけ。
  - PR 本文にも該当はない。
  - 再現性: e30928e1 の `cv.ts`（上流そのまま）に、スクリプトの `sed` 節だけを当てた。結果はコミットされた `cv.ts` とバイト単位で一致した。変わるのは 5 行（電話番号、URL、氏名、推薦者の行、個人サイト）。
  - golden: `getting-started__cv.json` は、置換後の 4 つの文字列（氏名、連絡先の行、推薦者の行、末尾の文）をそのまま含む。e30928e1 との差分はこの 8 行だけ。
  - `cv.ts` の残り（職歴の社名、学校名、成績、資格）は上流の作者が自分で公開したデモ本文。連絡先ではなく、このファイルでは氏名から切り離された。問題にしない。
    `templates/document-properties.ts` の `creator` と `LICENSE` に残る上流の作者名は、MIT の著作権表示と同じ公開名なので残してよい。
- m1（分類器の誤判定）、m2（`classification.json` の追従検査）: 約束どおり、ハーネスの PR に回す。
  今回 `classify.py` を上流 `src/` に対して回し直した。出力はコミットされた `classification.json` とバイト単位で一致した。
- m3: 解消。`--exclude='/assets/CrimsonText-*'` が入り、4 ファイルがツリーから消えた。NOTICE と ADR note も Kaushan だけになった。
- n1: 解消。ADR note は 26。
- n2: 解消。
  - `parrots.bmp` は 8bit パレット（biBitCount 8、無圧縮、847x450、382,678 バイト）。sha256 は `1b1065718d9750fe…`。
  - これを読む 3 デモ（images、image-links、base64-images）の golden は、このハッシュに更新されている。旧ハッシュ `a0718d75…` はツリーに 0 件。

## #956 からの変更
`git diff e30928e1 HEAD` のうち、main 由来（openpyxl、pr949）を除いたもの:
- `vendor-upstream.sh` の `sed` 節と Crimson Text の除外
- `make-images.py` で、BMP だけを `quantize(256)` にする変更
- NOTICE、`replacements.txt`、ADR note
- golden 4 件（cv と bmp のハッシュ）
- `pr956-round1.md`（個人情報はマスク済み）

ほかの変更は無い。

## Findings

### m1（Minor）: #938（du11）と ADR-0038 の末尾で衝突し、分類の数も変わる
- 根拠:
  - `git merge-tree pr938 HEAD` で `docs/adr/0038-docxjs-compatible-api.md` が衝突する。両方が末尾に節を足しているため。main とは衝突しない。
  - #938 の契約（`docxjs-option-contracts.mjs`）で `classify.py` を回すと、数が M1 48 / M2 3 / later 97 から M1 51 / M2 4 / later 93 に変わる。
    - later から M1 になるもの: `footnotes-and-endnotes__endnotes`、`__notes-with-their-content`、`__tables-in-notes`
    - later から M2 になるもの: `templates__footnotes-and-endnotes`
  - 追従の検査（round 1 の m2）はまだ無いので、古い `classification.json` や ADR の数字が入っても気づかない。
- 修正案: 後からマージする側で main を取り込み、ADR の衝突は両方の節を残して解く。そのうえで `classification.json` を再生成し、ADR note の数字（M1 48 / M2 3 / later 97 と、「26 draft-M1 demos are later」）を直す。どちらを先に入れてもよい。

### nit
- n1: `vendor-upstream.sh` の `sed` は、パターンが一致しなくても黙って通る。タグは固定なので今は再現するが、版を上げると個人情報が残りうる。
  置換の後に `grep -q` で置換後の値を確かめ、`grep -E 'linkedin\.com/in/|\.bio'` が 0 件であることを assert するとよい（任意）。

## 参考（PR の外）
- GitHub には `refs/pull/956/head` が残っていて、e30928e1 系の旧コミットを取得できる。利用者はこの ref を消せない。完全に消すなら GitHub Support への依頼が要る（owner の判断）。
  main と PR ブランチの履歴には入っていない。

## 確認したこと
- main（f29ac136）との `git merge-tree`: 衝突なし。
- CI（`gh pr checks 960`、レビュー時点）: `changes` は pass。`DOCX package tests`、`test, clippy, codegen --check`、`libreoffice` は pending。ほかは対象外で skip。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
