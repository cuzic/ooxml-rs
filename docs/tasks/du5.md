# styles: default・paragraphStyles・characterStyles（ADR-0038 M1 unit 5）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `new Document({ styles: { default, paragraphStyles, characterStyles } })`。ADR §3 の優先順位
  （upstream `src/file/file.ts:297-319`）を JS で解決し、plan の `styles.docDefaults`/`replace`/`add`/`remove` を出す。
- §3 の規則 (a)（`toc N` という名前の段落スタイルが別 id なら blank の `TOCN` を remove）と (b)（w:default の扱い）。
- 同名で別 id のスタイルは `DUPLICATE_STYLE_NAME`（既知の差として known-differences に理由つきで記録）。
- `basedOn`/`next`/`link`/`quickFormat`、スタイルの run/paragraph 書式は du4 と同じ正規化を使う
  （du4 がまだなら du1 の範囲の書式だけでよい。足りない分は du4 が足す）。
- Rust 側は G7（`replace_doc_defaults`、`replace_style`、`remove_style`、`add_style`、`add_builtin_style`）。
  plan の styles は blank のときだけ（load の styles は du13）。base があるときは `UnsupportedInUnit`。

## 受け入れ条件
- 優先順位の各段（既定 → default → paragraphStyles、後勝ち）、規則 (a)(b) の単体テストと e2e。
