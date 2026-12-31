# ImageRun（inline png/jpg/gif/bmp、transformation）（ADR-0038 M1 unit 8）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `new ImageRun({ type, data, transformation: { width, height, rotation, flip }, altText })`。data は
  Uint8Array/ArrayBuffer/Buffer/base64 文字列（upstream の受け付ける形）。px → EMU（9525）の変換。
- plan の `media[]`（バイト列の配列を index で参照、§1）と `inlines` の `image`。転送の形は du3 で決めたもの。
- floating（`floating` オプション）は契約外（`UNSUPPORTED_OPTION`）。`type` と中身の不一致は Rust で
  `MediaKindMismatch`、大きすぎる media は `PlanTooLarge`。
- `altText` は upstream と同じ `{ name, description, title }` を受け付ける（owner 決定 2026-12-31）。
  Rust 側は dg14 の `ImageOptions` の `name`/`title` と既存の `alt`。`docPr` の id は指定させない（契約外のキーは `UNSUPPORTED_OPTION`）。
- 表のセル・ヘッダー/フッター・脚注の中の画像は、それぞれのコンテナの unit が入ってから使えればよい
  （この unit は本文と、すでにある容器）。Rust 側は G8。

## 受け入れ条件
- 4 形式それぞれの e2e（python-docx の inline_shapes の大きさ）、回転・反転の XML、拒否の各コード。
