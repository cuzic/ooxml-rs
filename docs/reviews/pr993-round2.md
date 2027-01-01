# PR #993 レビュー（Opus, round 2）

対象: perf/docx-942-batch-notes @ 03b8a40cf92609fd3f09338fbf8f3c0d1000d039

## 結論（先に）
round 1 の M1・m1・nit はすべて直っている。`note_batchable` は、参照の直前の run がテキスト・tab・line 区切りだけでないとき（ページ区切り・段区切り）に逐次処理へ回す。
wasm の plan から作れる run はテキスト（rPr つき）・tab・区切りの 3 種だけなので、`After` の `check_text_only` で拒否される形は他に無い。
一括処理と逐次処理を 3,888 通りの計画（base 27 種 × run 18 種 × 形 8 種）で比べ、食い違いは 0 件だった。converged: yes。

## 前ラウンドの解消状況
- M1: 直った。`["r","pb","#","r"]` と `["r","cb","#","r"]` は逐次処理に回り、main と同じバイトになる。
  分類器の区切りの検査を外す変異（`_ if false && runs < total && …`）を入れると、`notes_batch_matches_one_by_one` が落ちる。
- m1: 直った。`HashSet<(para, after)>` への挿入は `job.after.is_some()` の後ろで短絡するので、集合には `After` の job だけが入る。
  これは旧来の `any`（`None` の job とは一致しない）と同じ判定で、拒否の種類も位置も変わらない（既存の `note position` テストは通る）。
- nit: 直った。`docxjs.d.ts` の `Packer` に「複数の問題があるとき、どの拒否を返すかは決めていない」と書かれた。ADR-0038 の note にも M1 と m1 が追記されている。

## Findings
なし。

## 確認したこと（問題なし）
- 一時プローブ（wasm の tests に追加し、コミットはしていない）で、`build_with(batch=true)` と `build_with(batch=false)`（main と同じ逐次処理）を比べた。
  - base: なし（blank）と `reference/fixtures/docx/*.docx` の全 26 件（`Document.load` 経路。既存の注記がある `sdk-ftEdNote` を含む）。
  - 参照の直前・直後に置く run: 書式のみ（b/i/u/color/sz/highlight/vertAlign）、右から左（bCs/szCs/lang bidi/font cs）、`a\nb`、`a\tb`、`a\t`、`\t`、`\n`、`a\r\nb`、
    ソフトハイフン U+00AD、改行しないハイフン U+2011、記号と補助面の文字、前後の空白、`&<>"'`、`tab`、line・page・column の区切り。
  - 形: 段落中の参照、段落先頭の run の直後、段落末尾、参照の後ろに区切りの run、足注と文末脚注の連続（末尾）、1 段落に複数の参照、同じ run が並ぶ後ろの参照。
  - 結果: 3,888 件のうち Ok 2,592 件（うち base あり 2,448 件）、一括処理を通ったもの 2,278 件（再索引の回数で判定）。Ok のものはすべて同じバイト、Err のものはすべて同じ code と path。
    base による拒否（変更履歴・保護・Strict・DTD・暗号化など）は、どちらも `/base` で同じになった。
- 空テキストの run は plan の段階（`plain_run`）で拒否されるので、経路に関係なく同じ。文字スタイル（rStyle）は wasm の plan から指定できない。
- hyperlink・bookmark・field・image を含む段落は分類器が偽を返し、計画全体が逐次処理を通る（main と同じ）。表を含む本文は `write_tree` を通り、この PR の影響を受けない。
- 手元で回したもの: `cargo test -p ooxml-docx -p ooxml-docx-wasm --lib`（`note` と `batch` で絞った）が通過。Node のテストは手元で回さず、CI の結果を見た。
- CI（レビュー時点）: DOCX package tests・docx-JS harness・python-docx read-back・Python（ubuntu）は緑。Rust（test/clippy/codegen）・Python（windows）・libreoffice は実行中。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
