# ooxml-docx: インライン画像の BMP・回転・反転と、セル・ヘッダー・注の中の画像

親: #726 G8（ADR-0038 M1 の `ImageRun`: inline png / jpg / gif / bmp、`transformation`）。

## 目的
upstream の `ImageRun({ type, data, transformation: { width, height, rotation, flip: { horizontal, vertical } } })` を、
ooxml-docx の公開 API で書けるようにする。
upstream は rotation を度で受け取り、`a:xfrm/@rot` に 60000 倍して書く。flip は `@flipH` / `@flipV` に書く
（`src/file/drawing/inline/graphic/graphic-data/pic/shape-properties/form/form.ts`、`src/file/paragraph/run/image-run.ts`）。
GIF は既に `sniff` が扱っている（`images.rs:137`）。

## upstream のソース
`docx` 9.21.0 を、リポジトリの外の一時ディレクトリに `git clone --depth 1 --branch 9.21.0 https://github.com/dolanmiu/docx` して読む。
信頼しない入力として読むだけにし、npm install もスクリプトの実行もしない（AGENTS.md の安全規則）。ネットワークが無ければ、PR の Open questions に書いて止める。

## スコープ
- 公開 API（`images.rs`）:
  ```rust
  /// Options of [`Document::insert_image_with`].
  #[derive(Clone, Debug, Default, PartialEq, Eq)]
  pub struct ImageOptions<'a> {
      pub size: ImageSize,
      pub alt: &'a str,
      /// `a:xfrm/@rot` in 60,000ths of a degree (ST_Angle); 0 writes no attribute.
      pub rotation: i32,
      pub flip_horizontal: bool,
      pub flip_vertical: bool,
  }
  impl Document {
      pub fn insert_image_with(&mut self, at: RunPosition, image: &[u8], options: &ImageOptions<'_>) -> Result<DrawingId>;
  }
  ```
  `insert_image` は `insert_image_with` を呼ぶ 1 行にする（出力は今と同じ bytes）。
  `#[non_exhaustive]` は付けない。外のクレートから `..Default::default()` で作れるようにするため。
- 回転は ST_Angle（xsd:int）なので、i32 の全範囲を受け付ける。度から 60000 倍への変換と、範囲の正規化は JS（ADR-0038 の M1 unit）が行う。
  `false` / `0` の属性は書かない（upstream も undefined のときは書かない）。
- BMP: `sniff` に `BM` のマジックと BITMAPINFOHEADER の幅・高さ・解像度（px/m）を足す。content type は `image/bmp`、拡張子は `bmp`。
  高さが負（top-down）なら絶対値を使う。ヘッダーが切れているものや幅・高さが 0 のものは `UnsupportedImage`。
  DPI は PNG の pHYs と同じく px/m から丸める。
- セル・ヘッダー・フッター・脚注・文末脚注の段落への挿入: `insert_image` は既に、その story の part に relationship を作るつくりになっている。
  これを各 story でテストして確かめる。動かない箇所があれば直す。各 story の part に、それぞれ自分の image relationship と
  media の再利用（同じ bytes なら part を共有し、relationship は part ごと）があることを確かめる。コメントの story は範囲外で、今の挙動のまま。
- ADR-0011 §3 に post-acceptance note「image options and BMP（ADR-0038 G8）」を書く。

## 受け入れ条件
- AGENTS.md の完了の定義。
- テスト:
  - `rotation` / `flip_horizontal` / `flip_vertical` が `pic:spPr/a:xfrm` に書かれる。0 / false では属性が無い。
  - `insert_image` の出力 bytes が変更前と同じ（既存のテストがそのまま通る）。
  - BMP（bottom-up と top-down、解像度あり / なし）の sniff。壊れた BMP は `UnsupportedImage`、byte-identical。
  - 表のセル、ヘッダー、フッター、脚注に挿入すると、各 part の `.rels` に image relationship ができる。
    同じ画像をヘッダーと本文に入れると media part は 1 つ。
  - 既存の拒否（サイズ範囲、W2 の `Operation::Format`）が `insert_image_with` でも byte-identical。
- 手書きの変異: BMP の高さの符号を無視する、flip の属性名を取り違える。テストが落ちることを PR 本文に書く。
- cargo fmt は実行しない。git も使わない。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/images.rs`、`crates/ooxml-docx/src/lib.rs`
- `crates/ooxml-docx/tests/**`
- `docs/adr/0011-docx-phase2-structure.md`（post-acceptance note だけ）

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。
