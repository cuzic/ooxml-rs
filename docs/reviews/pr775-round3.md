# PR #775 レビュー（Opus, round 3）

対象: loop-dg3a @ edeeafe5cf51705f6734c73206e3f25f3fe83aba

## 結論（先に）
round 2 の M1 は解消した。表の後ろにブロック要素（`w:p` `w:tbl` `w:sdt` `w:customXml` `w:altChunk`）が無ければ、`w:bookmarkEnd` などの非ブロック要素が続いても表の直後に `<w:p/>` が入る。
main の取り込み（b7f6a0e4）は生成物 2 つだけの再生成で、手での解消は無い。#776 と合わせた ooxml-docx のテストと clippy、`codegen --check` も通る。
ただし PR の CI の `libreoffice` ジョブが、round 1 から一貫して落ちている。新しい手動確認ファイル `docx/55-created-table.docx` が `tools/lo-check/expected.json` に無いため。
converged: no（Major 1）。

## 前ラウンドの解消状況
- M1（round 2）: 解消。プローブ（セル `<w:p>A</w:p>` + 後続、外側の本文に段落 X）:
  - `w:bookmarkEnd` / `w:commentRangeEnd` が後ろ: `After` で `…</w:tbl><w:p/><w:bookmarkEnd/></w:tc>`。`cells = [[1]]`、段落列 `["A","","","X"]`、再読み込みでも同じ。
  - `w:bookmarkEnd` の後ろに `w:p`（Z）: 段落を足さない（`…</w:tbl><w:bookmarkEnd/><w:p>Z</w:p>`）。
  - `Place::Before`: 錨の段落が後ろに残るので足さない（どのケースでも）。
  - 後ろが `w:sdt`: 足さない（round 2 と同じ）。後ろが別名前空間の `x:p`: 非ブロックとして段落を足す（安全側）。
  - `mc:AlternateContent` がセルの子にあると、中身が `w:p` でも非ブロックでも `UnresolvedSibling(w:tc)` で拒否。出力はバイト単位で同一（`refused` で確認）。挿入順序を決められない容器を拒否するのは安全側で、round 2 の容器判定とも合う。
  - 名前空間接頭辞の無い文書は `NamespaceNotInScope` で拒否、バイト単位で同一（従来どおり）。
  - 変異: `i >= pos` → `i > pos` で `create_table_trailing_paragraph` と `create_table_spans_heights_and_nesting` が落ちる。ブロックの一覧に `bookmarkEnd` `commentRangeEnd` を足す（round 2 の挙動に戻す）と `create_table_trailing_paragraph` が落ちる。

## Findings

### M1（Major）: `libreoffice` CI が新しい手動確認ファイルの manifest 漏れで落ちる
- 根拠: PR head edeeafe5 の CI run 52287263517（LibreOffice manual-check）の `Verify the bundle` が
  `ValueError: manifest coverage: missing=['docx/55-created-table.docx'], extra=[]`（`tools/lo-check/check.py:365`）で失敗。
  このブランチの LibreOffice manual-check は過去の run もすべて failure、main と他の PR は success。
  `crates/ooxml-docx/examples/manual_check.rs` の `55-created-table.docx` に対応する項目が `tools/lo-check/expected.json` に無い。
  CI 全緑でないのでマージできず、新しい表の LibreOffice での読み戻しも検証されていない。
- 修正案: `tools/lo-check/expected.json` に `docx/55-created-table.docx` を足す（例: `text`/`pdf_text` に `Joined` `Top` `Bottom`、
  `xml` に `.//w:tbl` 1、`.//w:gridSpan[@w:val='2']` 2、`.//w:vMerge[@w:val='restart']` 1）。既存の docx 項目と同じ形で書く。

## 確かめて問題なかったこと
- main 取り込み: `git show --remerge-diff b7f6a0e4` の差分は `codegen/report.txt` と `crates/ooxml-schema/src/generated/wml.rs` だけ。手での解消は無い。
- #776 と合わせて: `cargo test -p ooxml-docx --all-features`、`cargo clippy -p ooxml-docx --all-targets --all-features -- -D warnings`、`cargo xtask codegen --check` が通る（手元）。
- 他の open PR（#497 #196 ほか）は `ooxml-docx/src/tables.rs`、wml の allowlist・生成物に触らない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）
