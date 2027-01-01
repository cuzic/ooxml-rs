# PR #1002 レビュー（Opus, round 1）

対象: perf/docx-945-batch-blocks @ 123f5ec1d87eba2977ba47b11a5aa47b26a720ca

## 結論（先に）
`append_blocks` の拒否はすべて書き込みの前に決まり、失敗した一括処理の後で逐次処理を回しても、新しい文書で逐次処理を回したときと同じバイトになる。
深さの上限の境界は、一括処理と逐次処理でちょうど一致していた。
wasm の分類器は、10,800 通りの計画（27 種の base × 400 形）で逐次処理と食い違わなかった。
指摘はテストの穴 2 件と文書の細部 1 件で、挙動の誤りは見つからなかった。converged: yes。

## 前ラウンドの解消状況
初回のため、なし。

## Findings
### m1（Minor）: 深さの境界を確かめるテストが無い（Err ⇒ 無変更が、深さの計算が正確なことに頼っている）
- 根拠: `write_planned` は書き込みの途中で `Err` を返しても巻き戻さない。そのため「Err なら何も書かない」は、`plan_blocks` の深さの計算（セルの中身は `depth + 3`）が書き込み時の lens の検査と一致していることに頼っている。
  変異 `depth + 3` → `depth + 2` を入れると、一時プローブ（入れ子 78〜87 段、中身は空・テキスト・書式つき run・pPr・罫線つきセル・末尾の表）では
  58 件が「計画は通ったが書き込みが途中で `TooDeep` になり、書きかけが残った」になった。wasm はこの `Err` の後に逐次処理を重ねるので、書きかけの上に同じ内容をもう一度書くことになる。
  ところが PR のテスト（`append_blocks_refusals_write_nothing` の 200 段と `append_blocks_is_the_loop`、`table_batch_matches_one_by_one`）は、この変異でもすべて通る。
  200 段は、変異があっても計画の段階で拒否されるため。現在のコードは正しく、プローブでは 60 件すべてで一括処理と逐次処理の成否が一致した（Ok 31 件はバイトも同じ、Err 29 件は無変更）。
- 修正案: 上限の前後（既定の 256 で 83〜84 段あたり。葉は空のセルと、罫線つきセルの書式つき run）で、Ok なら逐次処理と同じバイトで再読込でき、Err なら `refused` で無変更であることを確かめるテストを足す。

### m2（Minor）: `table_batch_matches_one_by_one` は一括処理を通ったことを確かめていない
- 根拠: `batched` は Ok 同士の組の数で、一括処理を通ったかどうかは見ていない（ノート・画像・section end の base・AC の base のように逐次処理へ回ったものも数える）。
  変異 `let batched = false && batch && …`（一括処理を常に使わない）を入れても、このテストは通る。落ちるのは `table_build_walks_the_story_a_constant_number_of_times` だけで、こちらは単純な形（段落と 2 セルの表）しか見ていない。
  そのため、入れ子・結合・スタイルつきのセルなどが分類器で黙って逐次処理に回るようになっても（速度の退行）、どのテストも落ちない。PR 本文の「at least 60 batched successes asserted」も実態と違う。
- 修正案: 計画ごとに `docx::reindex_count()` の差で一括処理を通ったかを判定し、一括処理を通るはずの形（`t` `n` `m` `r` `e` `cn` `s` など）では実際に通ったことを assert する。

### nit: ADR-0011 の note の「`cells` are … in row-major order」
- 一括処理は `cells` を `HashMap` で引くので、順序は要件ではない（逐次処理の参照実装が逆順に回すための前提）。「順序は問わない」と書くか、順序の記述を消す。

## 確認したこと（問題なし）
- 一時プローブ（wasm の tests に追加。コミットしていない）で `build_with(batch=true)` と `build_with(batch=false)` を比べた。
  - base: blank と `reference/fixtures/docx/*.docx` の全 26 件（`Document.load` 経路。保護・Strict・DTD・暗号化・変更履歴・AC を含む）。
  - 段落 10 種: 空、テキスト、rPr を全部つけた run（b/bCs/i/u/color/sz/szCs/font cs/highlight/lang bidi/bdr/shd/vertAlign/caps/spacing/kern）、
    Heading1 と pPr 全部（jc/spacing/ind/keepNext/keepLines/bidi/outlineLvl/pBdr/shd/tabs）、tab・line・page・column の区切り、存在しないスタイル、
    `&<>"'`・U+00AD・U+2011・補助面の文字・`\t` `\n` `\r\n`・前後の空白、番号つき段落、pageBreakBefore と widowControl false と Title スタイル、Normal スタイルの空段落。
  - 形 4 種（10 × 10 の組み合わせ）: 2 セルの表（片方のセルに網かけ・罫線・余白・vAlign・幅）、段落・表・段落、入れ子の表の後ろに段落、
    vMerge と gridSpan と行の高さと見出し行と幅・layout・alignment つきの表（セルに段落・入れ子の表・段落）。
  - 結果: 10,800 件のうち Ok 3,852 件（再索引の回数から見て約 3,100 件が一括処理を通った）、Err 6,948 件。Ok はすべて同じバイト、Err はすべて同じ code と path。
    セルの中の番号つき段落（一括処理が拒否して逐次処理に回る）を、上位の番号つき段落の後に置いた形も含む。一括処理が番号の part を読んでから拒否しても、後の逐次処理の出力は変わらなかった。
- core の一時プローブ（`tests/tables.rs` に追加。コミットしていない）:
  - 深さの境界: 上の m1 のとおり、60 件すべてで成否が一致。一括処理の `Err` の後は、バイトも `paragraph_count` も元のまま。その文書で逐次処理を回した結果は、新しい文書で逐次処理を回した結果と同じ。
  - 本文の形 15 種（空、表で終わる、bookmarkEnd・sdt・customXml・proofErr・コメントと PI・開いた field・`w:ins`・moveFromRangeStart・permStart・altChunk で終わる）× sectPr の有無 × `batch_shapes` の 8 形:
    一括処理が Ok のものはすべて逐次処理と同じバイト。一括処理が Err のものは無変更で、その後の逐次処理は新しい文書での逐次処理と同じ。一括処理が Ok で逐次処理が Err のものは 0 件。
- 状態の漏れ: `plan_blocks` の中で `&mut self` が要るのは `check_batch_list` だけで、これも番号の part を読むだけ（`resolve_style` と `plan_new_runs` は `&self` で、スタイルを足さない）。
  再索引・generation・dirty は書き込みの後でしか変わらない。逐次処理のセルの逆順とスタイルの追加順の違いは、スタイルを足す経路が無いので起きない。
- 分類器: `Item` が `Run` 以外を含む段落・TOC・`ends`・セルの中の番号はすべて逐次処理に回る。一括処理を通ったときは `Written` が空のまま。
  `Written` を使う項目（ノート・ページ番号・セクション・TOC）は分類器がすべて除外するので、空のままで正しい。表の書式は `TableSpec::write_with` で共通なので、どちらの経路でも同じになる。
- 性能の主張: 負荷 11〜12 の下で main と PR を交互に 3 回ずつ測り、開始と終了の負荷も報告されていて、計測の規則どおり。残る二次の経路（表のある本文でのノート・画像・リンク・ブックマーク・field・TOC・セクション）は両 ADR の note と Open questions に書かれている。
- 他の PR との干渉: #1004 が ADR-0038 に触る（追記どうしの文書の衝突だけ）。#497 は `controls` だけで重ならない。
- CI（レビュー時点）: DOCX package tests・docx-JS harness・python-docx read-back・Python（ubuntu）は緑。Rust（test/clippy/codegen）・Python（windows）・libreoffice は実行中。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
