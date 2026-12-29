# numbering: numbering.config、bullet、instance・restart・custom（ADR-0038 M1 unit 6）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `new Document({ numbering: { config: [{ reference, levels }] } })` と `Paragraph({ numbering: { reference, level, instance, custom } })`、
  `bullet: { level }`。upstream `src/file/numbering/numbering.ts`（`createConcreteNumberingInstance`、
  `lvlOverride/startOverride` は 404-447）の規則を JS で再現し、plan の `abstractNums`/`nums` を出す。
- 番号付き段落には `ListParagraph` スタイル（`custom: true` は付けない、`properties.ts:415`）。
- 既定の bullet リストは bullet を使う段落があるときだけ足す（§4 と同じ規則を blank にも適用。差が出るなら known difference）。
- 同じ reference の config が 2 つは拒否。未定義の reference は `UNKNOWN_NUMBERING`。
- `LevelFormat`、`AlignmentType` の値、level ごとの paragraph/run 書式（du4 の正規化を使う）。
- Rust 側は G6（`add_abstract_numbering`、`add_numbering_instance`）と `apply_list`。

## 受け入れ条件
- instance と restart の組み合わせごとに、`w:num` と `startOverride` の数が upstream と同じことを単体テストで確かめる。
- e2e で番号の書式とレベルを読み戻す。
