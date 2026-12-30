# PR #800 レビュー（Opus, round 1）

対象: loop-dg5 @ 350207f0c412d62744295316dfadb70efd12c37b

## 結論（先に）
`add_header` / `add_footer` は仕様（docs/tasks/dg5.md）のスコープと受け入れ条件を満たしている。新しい part・content type・
main からの関係が 1 つの registry plan で入り、参照の書き換えは対象の `w:sectPr` の中だけに収まり、拒否はすべて byte-identical。
Blocker/Major は無し。converged: yes。Minor 2 件は follow-up でよい。

## 確認したこと
- 受け入れ条件: 参照なし・書き換え・3 節（真ん中に付けて 3 つ目が引き継ぐ）の各ケースで 3 種 × ヘッダー/フッターを作り、
  `insert_paragraph` で文字を入れて読み戻すテスト（`tests/headers.rs` の `build`）。part 名・content type・関係・
  `[Content_Types].xml` を確認している。T2 は `inherited_and_local` の `diff_range`。
- 拒否（範囲外、`NoSectionProperties`、`sectPrChange`、同種の参照 2 つ、旧 `r:id` が関係に無い、gate の `StaleFieldRisk`、
  registry の拒否）はすべて `to_bytes()` が入力と同一。拒否時に世代が進まないことも確認している。
- プローブ（コミットしていない）: `r` の URI が別の接頭辞（`xmlns:rel`）で宣言済みなら `rel:id` を使い宣言を足さない。
  節の上で `r` が別の URI に束縛されていると core が `r1` を宣言する。どちらも正しい。参照は `w:sectPr` の先頭（`pgSz` の前）に入る。
- 共有された参照の書き換えは対象の節だけを新しい part に向け、旧 part は残る（`replacing_shared_header_only_redirects_one_section`）。
- python-docx オラクル: 57 に追加したケースで、各節の `is_linked_to_previous` と first/even の文字を読む（CI の python-docx ジョブは緑）。
- manual_check は既存の 57 にケースを足しただけで、新しいファイルは無い（`tools/lo-check/expected.json` の追加は不要）。
- ADR-0011 の post-acceptance note「ADR-0038 G5」あり（追加の手順、書き換えと引き継ぎ、拒否）。
- `git merge-tree --write-tree origin/main HEAD`: 衝突なし。

## Findings
### m1（Minor）: `format_section` や `insert_section_break` の後、ヘッダー/フッター story の `sections()` が古いまま
- 根拠: `section_uses` を再計算するのは `from_bytes` と今回の `append_header_footer_story`（document.rs:557）だけ。
  `add_header(0, First)` の後に `format_section(0, title_page: Set(true))` を呼んでも `SectionUse.displayed` は false のまま
  （codex レビューの P2 と同じ）。節の分割でも節番号がずれる。dg4a 時点からある問題で、この PR が悪化させたものではない。
- 修正案: `reindex(StoryIndex::MAIN)` の後でヘッダー/フッター story の `sections` を再計算する（follow-up Issue）。

### m2（Minor）: 「新しい id が main part の `r:*` で使用済み」の拒否が `add_header_footer` の経路でテストされていない
- 根拠: `check_story_id` の単体テスト（structure.rs の `conflicting_story_id`）はあるが、`add_header_footer` から呼び出しを
  消す変異は落ちない。core が使用済みの値を避けるので現状は到達しないため、Minor。
- 修正案: 到達させるのが難しければ、PR 本文かコメントに「防御的な検査で、呼び出しの削除はテストで検出しない」と書く。

### n1（nit）: doc コメントに ECMA-376 Part 1 §17.10.5 の出典が無い
- 根拠: 仕様は引き継ぎを出典付きで doc コメントに書くよう求めている（ADR note には出典あり）。

### n2（nit）: `tools/lo-check/expected.json` の 57 に `headerReference` / `footerReference` の件数を足すと、LibreOffice 側でも参照が確認できる

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
