# PR #785 レビュー（Opus, round 2）

対象: loop-dg2b @ cd0826b978f28ec1b7aedef4ea4c6398af073e6b

## 結論（先に）
round 1 の指摘はすべて挙動で解消を確かめた。main の取り込み（690a6fd4）の手書き解消は 2 か所とも両方の追記を残しており、
改番の漏れも無い。`expected.json` の新項目は実際の出力と合う。m1 の境界テストは round 1 の変異（`extra` を 3→2）で落ちる。
新しい Blocker/Major は無い。CI は書いた時点で実行中（`changes` のみ pass、ほかは pending）。converged: yes（CI 緑が前提）。

## 前ラウンドの解消状況
- M1: 解消。`docx/56-formatted-runs.docx` の項目あり。`docx_manual_check` で生成したファイルの `word/document.xml` は
  `.//w:br[@w:type='page']` 1 件、`.//w:r/w:tab` 1 件。`require_text` は空白を正規化して部分一致を見るので、
  タブが空白になる LibreOffice のテキストで `"Bold Italic"` と `"Next"` が一致する（段落は `Bold`・タブ・`Italic`・改ページ・`Next`）。
  libreoffice ジョブの結果は未着。
- M2: 解消。`mergeable: MERGEABLE`、CI が起動した。`git show --remerge-diff 690a6fd4` で、`phase2_registries.py` は main の
  created-table 検査の後に formatted-runs 検査（56 番に改番済み）、ADR-0011 は G3a の note の後に G2b の note で、どちらも欠落なし。
  ほかの差分は改番と `expected.json` の追加だけ。旧名 `55-formatted-runs` は round 1 のレビューファイル以外に残っていない。
- m1: 解消。`structure::rich_depth_boundary` は `max_depth` 6 で `insert_runs`・`insert_paragraph_with` が Ok・再読込可、
  5 で両方 `TooDeep` かつバイト同一を確かめる。`structure.rs:170` の `3` を `2` にする変異でこのテストが落ちることを確かめた。
- nit（番号）: 解消（56 に改番）。

## Findings
なし。

## 確かめたこと
- `cargo test -p ooxml-docx --all-features --test structure`（40 件）と `--lib rich_depth_boundary` が通る。
  `cargo clippy -p ooxml-docx --all-targets --all-features -- -D warnings` が通る。
- 他の open PR に `tools/lo-check/expected.json`、`ooxml-docx/examples`・`tests/oracle`、ADR-0011 を触るものは無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）。マージは CI 全緑（特に libreoffice と python-docx read-back）を確かめてから。
