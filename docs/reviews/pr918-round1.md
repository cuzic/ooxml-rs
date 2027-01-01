# PR #918 レビュー（Opus, round 1）

対象: loop-dg14 @ c28eba6f5981b135a49f325000d29a9d05cd2352

## 結論（先に）
`name` と `title` は `wp:docPr` に書かれ、`pic:cNvPr` は従来の `Picture {id}` のまま（upstream docx 9.21.0 も
`pic:cNvPr` は docPr の name と無関係に固定値 `name=""` で、伝播しない。spec の「upstream と同じ扱い」を満たす）。
未指定時の出力は main と package 全体でバイト一致、拒否は byte-identical、エスケープも正しい。
converged: yes（Blocker/Major なし。Minor 2 件は follow-up でよい）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- upstream: `src/file/drawing/doc-properties/doc-properties.ts` は `name`（既定 `""`、空でも書く）、
  `title` は truthy のときだけ書く。`pic:cNvPr`（`non-visual-properties.ts`）は `id=0 name="" descr=""` 固定。
  PR の挙動（空の name はそのまま書く、空の title は省く、cNvPr に伝播しない）は upstream と一致。
- 未指定時のバイト一致: fixture 6 件に `insert_image` と `insert_image_with`（rotation/flip/Emu size）を入れた
  `to_bytes()` を、main の `src/` と PR の `src/` で生成し `cmp` → 一致。
- エスケープ: name `a\tb\nc\r\nd "q" 'x' ]]> &amp;`、title `t\u{a0}😀\u{FFFD}<>` →
  `&#9;` `&#10;` `&#13;&#10;` `&quot;` `&amp;amp;` `&lt;` で出力、再読込で元の文字列に戻る（属性値正規化で失われない）。
- 拒否: `\u{1}` を name / title に入れると `InvalidXmlChar` で byte-identical（既存の `refused` ヘルパー）。
  preflight を外すと `set_attr` が木の編集途中で失敗して package が変わるので、preflight は必須で、テストが守っている。
- 呼び出し元: `ImageOptions` の構造体リテラルは workspace 内で `images.rs:248`（`..Default::default()` 付き）と
  テストのみ。bindings / packages / examples は `insert_image` 経由で影響なし。同じファイルに触る open PR なし。
- CI: 全ジョブ緑（Rust test/clippy/codegen、libreoffice、python-docx read-back、Python binding、DOCX package）。

## 手書き変異（すべて既存または新規テストで落ちた）
| 変異 | 落ちたテスト |
| --- | --- |
| `map_text(name)` を外す | `invalid_image_name_or_title_leaves_package_unchanged`（byte-identical 違反） |
| `map_text(title)` を外す | 同上 |
| 空 title も書く | `inline_image_name_and_title` |
| name を `pic:cNvPr` にも書く | `inline_image_name_and_title` |
| 空 name で `Picture {id}` に戻す | `inline_image_name_and_title` |
| 既定 name を `Picture` に変える | `inline_picture_xml_part_and_relationship`（既存 golden） |

## Findings
### m1（Minor）: 「未指定 ⇒ package 全体がバイト一致」のテストが無い
- 根拠: spec の受け入れ条件は `insert_image_with` 出力の byte-identical。既存 golden は本文の XML だけを見る。
  本レビューのプローブ（main と PR の `src/` で同じ入力の `to_bytes()` を `cmp`）では一致した。
- 修正案: follow-up で、既定 options の `to_bytes()` の digest を固定するテストを足す（挙動は正しいので必須ではない）。

### m2（Minor）: PR 本文に手書き変異が書かれていない
- 根拠: spec の受け入れ条件は「新しい検査ごとに手書き変異を 1 つ、PR 本文に列挙」。本文は loop の verify 結果だけ。
  上の表で全検査について変異が落ちることを確認済み。
- 修正案: 上の表を PR 本文に転記すれば足りる。

### n1（nit）: `ImageOptions` は `#[non_exhaustive]` でないので、フィールド追加は外部の構造体リテラル
（`..Default::default()` なし）を壊す。workspace 内には該当なし。既存の設計なのでこの PR では変えなくてよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
