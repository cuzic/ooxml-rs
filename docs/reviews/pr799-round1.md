# PR #799 レビュー（Opus, round 1）

対象: loop-dg7a @ 5d0559ad14fed074d3677f7d5b94ccbdc349b6e3

## 結論（先に）
タスク仕様 `docs/tasks/dg7a.md` のスコープと受け入れ条件は、worker が needs_input で止まった後の分も含めて実装済み
（`StyleSpec` の 5 フィールド、`add_builtin_style`、固定の表と latent 名の検査、`link` の逆種類検査、allowlist と再生成、ADR-0011 note、
仕様のテスト一式）。Blocker/Major は無い。ただし main と `tests/phase2_registries.rs` の末尾で衝突しており（CI が走らない）、
main の取り込みが要る。converged: yes（取り込み後に CI 全緑で可）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 受け入れ条件のテスト: latent だけの `List Paragraph` → customStyle 無しの `w:style` が 1 つ増え、styles.xml 全体の一致と
  `unchanged_parts` で他の span・part 不変; `based_on: Some("a")`（日本語 Word の Normal id）; 新フィールドのスキーマ順
  （name, basedOn, next, link, uiPriority, semiHidden, unhideWhenUsed, qFormat）; 拒否 7 種（組み込みでない名前、既存名、
  使用中 id、link 種類違い、存在しない link、W1/W3、styles part 無し）はすべて `refusals` で byte-identical を確認している。
- 既存 `add_style` は `quick_format: Some(true)` で XML 一致の assert が不変、latent 名の `BuiltInStyleName` 拒否も残る。
- 検査はすべて `insert` の前にあり、Err ⇒ byte-identical を壊す経路は見つからなかった。
- プローブ: table / numbering 種の `link` は既存の `InvalidValue { what: "style kind" }` で先に拒否される（逆種類の写像が
  table に効く心配は無い）。`add_style` の custom スタイルでも character への link は通る。
- `cargo test -p ooxml-docx --all-features --test phase2_registries`: 29 passed（手元）。
- manual_check は既存の構造体リテラルにフィールドを足しただけで新しいファイルは無い。`tools/lo-check/expected.json` の追加は不要。
- 他の open PR: #798（dg4b）が `codegen/allowlist/wml.toml`、`codegen/report.txt`、`generated/wml.rs`、ADR-0011 に触る。
  後からマージする側で生成物の再生成が要る。

## Findings
### m1（Minor）: main と衝突している（CONFLICTING、CI 未実行）
- 根拠: `git merge-tree --write-tree origin/main HEAD` → `crates/ooxml-docx/tests/phase2_registries.rs` の末尾で、main の
  custom numbering のテスト群と本 PR の 2 テストが同じ位置に追加されて衝突。ほかのファイル（生成物を含む）は自動マージ。
  main 側に `StyleSpec` の新しいリテラルは無いので、両方残せば型エラーは出ない見込み。
- 修正案: main を merge で取り込み、衝突は両方のテストを残して解く。生成物は `cargo xtask codegen` で再生成して `--check` を通す。

### m2（Minor）: 変異テストの記録が PR 本文に無い
- 根拠: 仕様は 3 つの手書き変異（組み込みの表の検査を外す、link の種類検査を外す、customStyle を書く）と、テストが落ちることの
  記載を求める。コードを読む限り、それぞれ `toc 10`・`StyleTypeMismatch`・XML 全体一致の assert で落ちるが、本文に記録が無い。
- 修正案: 取り込みの際に 3 変異を回し、結果を PR 本文に書く。

### n1（nit）: 組み込み名を呼び出し側の綴りのまま書く
- 根拠: `add_builtin_style(&style("HEADING 1"))` → `<w:name w:val="HEADING 1"/>`、id `HEADING1`。照合は大文字小文字無視なので
  Word 側は認識する見込みだが、`styles.xml` の正規の綴り（`heading 1`）にそろえると後続の名前検索と diff が安定する。
- 修正案: 固定の表または latent の `w:name` の綴りで書く（任意。dg7b で扱ってもよい）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
