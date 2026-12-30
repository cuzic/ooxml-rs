# PR #863 レビュー（Opus, round 2）

対象: perf/docx-wasm-linear-build @ 8046767adf96005df5ecf1934abbd9f74c56b973

## 結論（先に）
B1 と M1 は直った。一括の可否（`can_append_paragraphs`）と全拒否は最初の書き込みの前に決まり、AC の base・末尾区切りの base は
一括を試さずに旧経路（1 段落ずつ）へ行くので、二重書き込みは起きない。後半で失敗する plan は 4000/8000 段落で 0.12/0.15 s
（round 1 は 10.3/87.9 s）。AC の base と末尾区切りの base は旧経路のまま二乗だが、main と同じ経路で悪化ではない
（別 Issue で扱う前提）。converged: yes。

## 前ラウンドの解消状況
- B1: 解消。`append_paragraphs_at` は gate・NoBody・InsideField・SectionBreakAtEnd・AC（`can_append_paragraphs`）・各 item の
  style/format/runs の検査をすべて書き込みの前に済ませる。書き込み中の `?` は、(a) 1 個目の `body.insert::<P>()`（書く前に失敗）、
  (b) 2 個目以降の `insert_at::<P>(i+1)`（前が新しい `w:p`、後ろが 1 個目と同じ隣接要素。AC が無いので `plan_insert_at` の
  走査は走らない）、(c) `write_paragraph_properties` と `ParagraphPlan::write`（深さは `check_new_content` と style 検査、
  prefix は `check_prefixes` / `wml_prefix_in_scope` で先に見ている）で、true なのに途中で落ちる入力は読んだ範囲でもプローブでも見つからなかった。
  wasm は `can_append_paragraphs()` が false なら一括を呼ばないので、旧経路が汚れた文書から始まることは無い。
  AC の base で t0 が 1 回だけのテストもある。
- M1: 解消。`BatchError { index, step }` → `{path}` / `/style` / `/pPr` / `/inlines` の写しは、下のプローブ 12 base × 4 plan で
  旧経路と code・path がすべて一致し、Ok の 28 件はバイト一致。時間は上の通り線形。
- m1: 解消（`append_paragraphs_refuses_deep_bodies_and_a_closing_section_break`）。
- m2: 解消（item が要る gate だけを見る。`append_paragraphs_checks_only_the_gates_it_needs`）。
- m3: 1000 と 4000・比 < 8 に変更済み。下の m1 を参照。
- nit: 解消（`[b].len() + 4`）。

## 確かめたこと
- `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features`（debug、負荷平均 80〜110）: 全件通過（`build_time_is_not_quadratic` を含む）。
- 旧経路との比較プローブ（`build_with(.., true)` 対 `false`、commit しない）。base: 既定名前空間（`xmlns=W`）、`ns0:` prefix、
  本文 `w:sectPr` なし、空の本文、本文なし、`w:sectPr` の後ろに外来要素、末尾で開いた field、末尾 `w:sdt`、`w:sdt` 内の AC、
  `w:sectPr` の後ろの AC、`m2:` prefix の AC、末尾の表のセル内 `w:pPr/w:sectPr`。plan: run 付き + style + pPr + 改ページ、
  空段落 + pPr、改ページのみ、style のみ。拒否（NamespaceNotInScope の inlines/pPr/style、NoBody、StaleFieldRisk、
  UnresolvedSibling、SectionBreakAtEnd）は code と path が一致、成功はバイト一致。
- release 時間（負荷平均 85〜95、1 回ずつ）: 後半で失敗 4000 段落 0.125 s、8000 段落 0.151 s。成功 4000 段落 0.217 s、8000 段落 0.410 s。
  AC の base で 4000 段落は一括側 14.0 s / 旧経路 11.2 s（どちらも同じ 1 段落ずつの経路で、差は負荷の揺れ。main と同じ）。
- 他の open PR で `structure.rs` / `doc.rs` / ADR-0011 / ADR-0038 に触れるものは無い。

## Findings

### m1（Minor）: `build_time_is_not_quadratic` は時間の比なので、過負荷の CI で偶発的に落ちうる
- 根拠: 今回は負荷平均 80〜110（32 コア）で通ったが、修正者は負荷平均 170 で 1 回落ちたと報告している。線形で比約 4、閾値 8 なので、
  4000 側の 3 回すべてが混雑に当たると超える。二乗の変異（1 段落ずつ）は比約 16 で、区別自体は十分。
- 修正案（どれか 1 つ）: (a) 時間ではなく作業量を数える。`append_paragraphs_at` と `insert_runs` の再索引
  （`reindex_counted` / `reindex`）の回数を `#[cfg(test)]` のカウンタで数え、N によらず 1 回であることを確かめる
  （1 段落ずつに戻す変異で N 回になり落ちる）。(b) 時間のテストは `#[ignore]` にして main の CI（全件）だけで `--ignored` で回す。
  (c) 落ちたときに 1 度だけ測り直す。(a) が安定で、変異も確実に落とせる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
