# PR #911 レビュー（Opus, round 2）

対象: loop-du5 @ fe6f8045630cc7a066fd765489f6b916284fbbcc

## 結論（先に）
round 1 の M1 は誤りだった。upstream 9.21.0 の `styleNameOf`（`src/file/styles/styles.ts:62-65`）は名前を
`String(name).toLowerCase()` で比べるので、規則 (a) は大文字小文字を無視する。round 1 の `9d9d7ef4` の挙動が upstream と一致していた。
fe6f8045 の「完全一致」への変更で、upstream が `Ok` で書く入力（`name: 'TOC 2'`）を `DUPLICATE_STYLE_NAME` で拒否するようになった。
この拒否は known-differences の理由（「upstream writes both」）に当たらない。新しいテストのコメントも upstream について誤ったことを書いている。
m1 と m2 は直っている。converged: no。

## 前ラウンドの解消状況
- M1: 取り下げる（round 1 の誤り）。この修正は差し戻しが必要（下の M1）。
- m1: 解消。`remove: ["TOC1","TOC1"]` は `/styles/remove/1` で `InvalidPlan` になる（`invalid_style_operations_return_no_bytes_and_load_is_gated` で確認）。
- m2: 解消。プローブ: `paragraphStyles: [{ id: 'Blank', name: '' }]` → add `["Blank","Blank"]`。upstream の `style.ts:171` と同じ。
- m3: 未対応。merge 順の問題で follow-up のまま。

## Findings
### M1（Major）: 完全一致の規則 (a) が、upstream が `Ok` で書く `TOC 2` を拒否する
- 根拠: upstream の `styles.ts:62-65` は `styleNameOf` で名前を小文字にし、`otherNames.has(styleNameOf(child))`（`:188-191`）で比べる。
  このため `paragraphStyles: [{ id: 'Entry', name: 'TOC 2' }]` では、upstream は TOC2 を消し、Entry だけを `Ok` で書く。
  fe6f8045 のプローブでは `ERR DUPLICATE_STYLE_NAME at Document.styles.paragraphStyles[0].name` になる。
  `name: 'toc 2'` では従来どおり `remove: ["TOC2"]`。
  known-differences.json と ADR §3 は `DUPLICATE_STYLE_NAME` を「upstream writes both」の場合として記録している。この入力では upstream は両方を書かないので、記録のない差になる。
  `docxjs-model.test.mjs` の新しいテストのコメント（「`TOC 2` is not `toc 2`」）と `tests/plan.rs` の新しいケース
  （`remove TOC2` + `name: "TOC 2"` → `InvalidPlan`）は、この誤りを期待値として固定している。
- 修正案: M1 の部分だけを 9d9d7ef4 に戻す。具体的には次のとおり。
  - `normalize.mjs` の正規表現を `/^toc ([1-9])$/i` に戻す。ASCII の `/i` は、`toLowerCase()` した名前が `toc N` になる入力と同じ範囲に一致する。
  - `doc.rs` の比較を `eq_ignore_ascii_case` に戻す。
  - `plan.rs` の `"TOC 2"` の拒否ケースを外す。ok 系の `"toc 1"` はどちらでもよい。
  - JS テストを「`TOC 2` → `remove: ['TOC2']`、Entry の name は `TOC 2` のまま」に書き換え、根拠として `styles.ts:62-65` を引く。
  - m1・m2 の修正は残す。

## 確認したこと
- 手元: `bash packages/docx/build.sh`（heavy.sh 経由）、`cargo test -p ooxml-docx-wasm --all-features`（2+24 pass）、
  `node --test packages/docx/test/docxjs-*.test.mjs`（34 pass）はすべて緑。新しいテストが誤った期待値を固定しているので、緑でも M1 は残る。
- `DUPLICATE_STYLE_NAME` の fold（`normalize.mjs` の `toLowerCase`）は、規則 (a) の後に動く。完全一致にすると、大文字を含む `toc N` の変種は
  すべてここで拒否される。`Ok` のまま黙って違う出力になる経路はない（拒否で出力なし）。
- explicit な `TOC2`（別名）と `Entry`（`TOC 2`）を併用した場合: upstream は identity で factory の TOC だけを対象にするので、両方を残す。
  この PR も remove しない。一致。

## CI
`gh pr checks 911`（fe6f8045）: DOCX package tests と `test, clippy, codegen --check` は pass。libreoffice は pending。残りは skipping。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1（m3 の持ち越し）/ nit 0）
