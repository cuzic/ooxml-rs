# PR #789 レビュー（Opus, round 1）

対象: loop-dg6 @ 19ec45a8b67793fcfe79fa6ac6d361b82a7341ca

## 結論（先に）
converged: yes。numbering.xml の構造（abstractNum は既存の abstractNum の後・w:num の前、numIdMacAtCleanup の前に w:num）、
採番（abstractNumId / numId は styles を含む走査の最大 + 1）、決定的な nsid、w:lvl の子のスキーマ順、lvlOverride/startOverride、
検査と Err ⇒ byte-identical、numbering part が無い文書での part・関係・content type の追加を、プローブで確かめた。
Blocker/Major は無い。Minor 2 件はテストの穴で、挙動は正しい。
マージ前に main の取り込みが要る（`docs/adr/0011-docx-phase2-structure.md` の末尾が #785 と衝突。両方の note を残せばよい）。

## 前ラウンドの解消状況
（round 1）

## 確かめたこと（プローブ、コミットしない）
- 子の順序: `start, numFmt, isLgl, suff, lvlText, lvlJc, pPr, rPr` を CT_Lvl の順で書く。lvlRestart/pStyle/lvlPicBulletId/legacy は
  タスク仕様の「決定」で M1 外。
- 既存の numbering（abstractNum id=2・num id=3・numIdMacAtCleanup）に定義と override 付き instance を足すと、新しい abstractNum は
  既存の abstractNum の直後、新しい w:num は既存の w:num の後で numIdMacAtCleanup の前。既存要素のバイトは不変（diff_range は挿入 2 か所を含む 1 区間だけ）。
- numbering part が無い文書: `/word/numbering.xml` の Override と numbering 関係が足される。続けて `create_list` を呼んでも
  abstractNumId・numId・nsid が重ならない。
- 後のレベルの planner の拒否（`tabs = Set(vec![])` → `InvalidValue`、フォント名の `\u{1}` → `InvalidXmlChar`）でも ZIP はバイト同一
  （clone した XmlDocument に書き、`save_numbering` の前に `Err`）。
- pPr（keepNext/spacing/jc）と rPr（b/highlight）は空の容器へのプランでスキーマ順に入る。`Clear` は何も書かず、容器も書かない（既存テストも確認）。
- `NumberFormat` は XSD の ST_NumberFormat 63 値から `custom` を除いた 62 値と一致。
- 手書き変異: `%0` の拒否（`tail.starts_with('0')`）を消す → `custom_numbering_refusals` が落ちる。nsid の走査を 0 から始める →
  `custom_numbering_preserves_loaded_definitions` が落ちる。
- CI: Rust ジョブ（test/clippy/codegen --check）はレビュー時点で pending、ほかは緑。

## Findings
### m1（Minor）: 後のレベルの書式（planner）拒否の byte-identical テストが無い
- 根拠: `write_level` の `plan_paragraph`/`plan_run` は 2 番目以降のレベルで初めて失敗しうる（Codex の P3 と同じ）。
  プローブでは無変更だったが、`custom_numbering_refusals` は `text` と `level`/`start` の拒否しか押さえていない。
- 修正案: `[level(0, …), level(3, …) with paragraph.tabs = Set(vec![])]` と、run のフォント名に制御文字を入れた場合の `refusals(...)` を足す。

### m2（Minor）: T2 のテストが span diff ではなく `contains` による確認
- 根拠: `custom_numbering_preserves_loaded_definitions` は旧要素の文字列が出力に含まれることだけを見る。タスク仕様の共通節は
  `diff_range` などでの T2 span diff テストを求めている。挙動はプローブで問題なし。
- 修正案: 変更前後の numbering part を比べ、挿入区間の外（先頭から旧 abstractNum の終わりまで、旧 w:num から末尾まで）がバイト同一であることを確かめる。

### 情報（指摘ではない）
- 他 PR との干渉: #786 とは ADR-0011 末尾が衝突、#787 とは `crates/ooxml-schema/src/generated/wml.rs` が衝突（`cargo xtask codegen` で再生成）。後から入る側が main を取り込む。
- 新しい manual_check ファイルは無いので lo-check の項目は不要。
- PR 本文に変異の記述が無い（タスク仕様の共通節）。上の 2 つで代わりに確かめた。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
