# PR #814 レビュー（Opus, round 2）

対象: loop-dg10a @ b7c4bc619e292a8e7442f54a5065ea50e502c807

## 結論（先に）
M1 は挙動で解消を確認した（拒否は byte-identical、検査を外すと新しいテストが落ちる）。同じ状態（TOC が最後のセクションの外）
に届く別の経路は見つからなかった。Blocker/Major は 0。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`toc.rs:191-197` の `SectionBreakAtEnd`（`insert_table` の `tables.rs:1777` と同じ条件）。
  変異 `if false && after && …` で `after_final_section_paragraph_is_refused` が落ちることを確認。ADR-0015 の note も更新済み。
- m1 / m2 / n1 / n2: 未対応（Minor / nit。follow-up でよい）。

## 追加で試した経路（使い捨てのプローブ、すべて期待どおり）
- `Before(最後の段落)`: `Ok`、sdt は最後の sectPr 段落の前（セクション内）。
- body 直下の `w:sectPr` と段落の sectPr の両方: `After(最後の段落)` は `Ok`、sdt は body の sectPr の前で最後のセクションに入る。
- 途中の段落の sectPr の直後（`After(p0)`、後ろに段落あり）: `Ok`、sdt は次のセクションの先頭。
- 最後の sectPr が block sdt の中の段落: その段落を錨にすると `UnsupportedContext { "w:sdt" }`、その前の body 段落の後なら
  sdt の前に入りセクション内。
- 最後の段落の後に body 直下の `w:bookmarkEnd`: `SectionBreakAtEnd`、出力は byte-identical。
- `w:pPrChange/w:pPr/w:sectPr` だけを持つ最後の段落: `TrackedPropertyChange` で拒否（byte-identical）。
- sectPr 段落の後に表が続き body の sectPr が無い: `Ok`、sdt は表と同じ（入力で既に既定設定の）最後のセクションに入る。
  入力がもともと持つ形で、この PR が作る状態ではない。

## Findings
新しい指摘なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2 — round 1 の m1 m2 n1 n2 が残る）
