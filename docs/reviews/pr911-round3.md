# PR #911 レビュー（Opus, round 3）

対象: loop-du5 @ ce501584fa0884bd6417abdbf467302cc77e1bbe

## 結論（先に）
round 2 の M1 は挙動で直った。規則 (a) はまた大文字小文字を無視し（`/^toc ([1-9])$/i` と `eq_ignore_ascii_case`）、
`name: 'TOC 2'` は TOC2 を消して `Ok` になる。upstream の `styles.ts:62-65` と同じ。m1・m2 も保たれている。
新しい Blocker/Major はない。ただし main（#917 du12 TOC）と 4 ファイルで衝突しているので、そのままではマージできず CI も走らない。
converged: yes（衝突の解消は別作業。解消後の CI 全緑が条件）。

## 前ラウンドの解消状況
- M1（round 2）: 解消。JS テスト `rule (a) ignores name case; …` が `remove: ['TOC2']` と name `TOC 2` の保持を確かめる。
  Rust は `style_plan_resolves_forward_links_and_preserves_default_marks` が `name: "TOC 1"` + `remove TOC1` を `Ok` で通す。
  誤った拒否ケース（`TOC 2` → `InvalidPlan`）は `tests/plan.rs` から外れた。
- m1: 保持。`remove: ["TOC1","TOC1"]` → `/styles/remove/1` の `InvalidPlan` のケースが残っている。
- m2: 保持。`{ id: 'Blank', name: '' }` → name `Blank` の assert が残っている。
- m3: 未対応のまま（follow-up）。

## 変異
- `normalize.mjs` の `/i` を外す → `docxjs-model.test.mjs` が 1 件落ちる（27 pass / 1 fail）。
- `doc.rs` の `eq_ignore_ascii_case` を `==` に戻す → `style_plan_resolves_forward_links_and_preserves_default_marks` が落ちる（23 pass / 1 fail）。

## Findings
### m4（Minor）: main の du12 と合わせると、TOCN を名前なしで上書きした文書の TOC が upstream と違って拒否される
- 根拠: du12 の `Document::toc_style`（main の `crates/ooxml-docx/src/toc.rs:162-178`）は `toc N` の名前で引き、
  一致がなければ `UnknownStyle` を返す。upstream の `entryStyleOf`（`heading-entries.ts:430-431`）は名前で引けなければ
  id `TOCN` に落ちる。du5 では `paragraphStyles: [{ id: 'TOC2', run: { bold: true } }]` のように名前を省いた上書きが
  名前を id（`TOC2`）にするので（m2 の規則、`style.ts:171`）、名前 `toc 2` を持つスタイルがなくなる。
  これに level 2 の見出しを含む `fromHeadings` の TOC を加えると、upstream は `TOC2` で `Ok`、こちらは `UnknownStyle` で拒否になる。
  `name: 'Contents 2'` のように別名を付けた場合も同じ。出力は出ない（拒否）ので Minor。
  doc.rs ではスタイルの適用（`apply_styles`）が TOC の挿入より先なので、du5 が TOCN を別 id（`name: 'TOC 2'` の Entry）に置き換えた場合は、
  `style_ids_by_name("toc 2")` が Entry 1 つに当たり、upstream の `find` と同じスタイルになる。
  衝突のため、結合後の挙動はプローブではなくコードを読んで確認した。
- 修正案: 衝突解消の後か follow-up で、`toc_style` の一致なしの経路を `TOC{level}` の id に落とす（upstream と同じ）。
  それまでは known-differences に記録する。結合後のテストに上の入力を 1 件足す。

## main との衝突
`git merge-tree` で HEAD と origin/main（03f3327f、#917 を含む）の衝突を確認した: `crates/ooxml-docx-wasm/plan.schema.json`、
`crates/ooxml-docx-wasm/src/plan.rs`、`crates/ooxml-docx-wasm/tests/plan.rs`、`docs/adr/0038-docxjs-compatible-api.md`。
`doc.rs`、`normalize.mjs`、JS テストは自動でマージされる。衝突は解消していない（Codex の仕事）。

## 確認したこと
- 手元: `bash packages/docx/build.sh`（heavy.sh 経由）、`cargo test -p ooxml-docx-wasm --all-features`（2+24 pass）、
  `node --test packages/docx/test/docxjs-*.test.mjs`（34 pass）。

## CI
`gh pr checks 911`: no checks reported。PR は `CONFLICTING`（mergeStateStatus `DIRTY`）なので CI が走っていない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2（m3 の持ち越し、m4）/ nit 0）。マージの前に main の取り込みと CI 全緑が必要。
