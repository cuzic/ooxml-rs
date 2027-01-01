# PR #941 レビュー（Opus, round 4）

対象: loop-du8 @ a41c4c6eed619f2107c7d7b11c5c3f6456c7e871

## 結論（先に）
round 3 の M1 は挙動で解消を確認した。`a, img, 後方リンク, SEQ, b, img` は `UnsupportedContext` で拒否され、
読み込んだ base は変わらない。round 3 で正しかった並びは、blank base、読み込んだ base、画像を含む base のどれでも plan の順のまま書かれる。
新しい Blocker と Major は見つからなかった。converged: yes。

## 前ラウンドの解消状況
- M1（リンクの後のフィールドが後ろの画像の後に `Ok` で書かれる）: 解消した。anchor 探索で文字数 0 の run を飛ばすのは、`end <= offset` の間だけになった
  （doc.rs `apply_later`）。`a img L SEQ b img`、`img L SEQ b img`、`a img L SEQ b img c`、番号付き段落の `a img L SEQ b img`、
  `a img L PAGEREF b img`、外部リンクの `a img E SEQ b img`、`a img br L SEQ b img` はどれも `UnsupportedContext` になる。
  これは画像が無い `a L SEQ b` と同じ拒否である。テスト `field_after_a_link_is_refused_even_with_images_around` が追加されている。
  修正を戻す変異（`&& end <= offset` を消す）を入れると、このテストは落ちる。ADR-0038 の Known differences にも書かれている。

## 確認したこと
- 手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`（全部 ok）、同じ範囲の clippy `-D warnings`（ok）、
  `packages/docx/build.sh`、`node --test packages/docx/test/*.test.mjs`（81/81）、`node packages/docx/scripts/gen-contracts.mjs --check`（exit 0）。
- プローブ（一時的な統合テスト。コミットしない）。3 種類の base で回した。blank、`b0` だけの段落を読み込んだ base、
  `q img r SEQ s img` の段落を持つ base（画像と SEQ をすでに含む）である。`Err` のときは base のバイト列が変わらないことを assert した。
  どのケースでも 3 種類の base の結果は一致した。ただし画像を含む base に番号付きの plan を重ねる場合は、既存の `StaleFieldRisk` で拒否される（base に SEQ があるため。base は変わらない）。

  | plan の並び | 出力 | 判定 |
  | --- | --- | --- |
  | `a img SEQ b` / `img img SEQ b` / `a img img SEQ b img` / `img SEQ` / `img L` / `img img L b` | plan の順 | 正しい（画像の連続、段落の先頭と末尾） |
  | `a br img SEQ b` / `br img SEQ b` / `a tab img SEQ b` / `a img br SEQ b` / `a img L br SEQ b img` | plan の順 | 正しい |
  | `a img SEQ SEQ b` / `a img L L b` / `a img SEQ b SEQ c` / `a img SEQ` | plan の順 | 正しい |
  | `a E img SEQ b` / `a img PAGEREF b img` / `a img L b img` / `a SEQ b img` | plan の順 | 正しい |
  | `img SEQ b img SEQ c` / `a img SEQ b img SEQ c` / `ab img SEQ c img SEQ d` | plan の順 | 正しい（段落の中で 2 回目の同じ文字位置ではない画像） |
  | `a img img L b img img SEQ c` / `a img L b img SEQ c` / `a img SEQ b img img L c` / `a img L b img L c` | plan の順 | 正しい（リンクの `grew` でずれた後の画像の数え方） |
  | 番号付き段落の `a img img SEQ b img` / `img SEQ b` | plan の順 | 正しい |
  | `a img L SEQ b img` ほか上記の M1 の並び | `UnsupportedContext`（base は変わらない） | 正しい |

## Findings
なし。

## 他の PR
#937（du9）、#938（du11）、#940（du7）が同じ `plan.rs`・`doc.rs` に触る状態は round 3 と同じ。表のセルの中の画像は、#940 がマージされた後に追従する側で確かめる。

## main と CI
- `git merge-tree --write-tree origin/main HEAD`: 衝突しない。origin/main は d1da5adb で、PR head に含まれている。
- `gh pr checks 941`（head a41c4c6e）: Rust（test/clippy/codegen）、DOCX package tests、libreoffice、changes が pass。残りは skipping。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
