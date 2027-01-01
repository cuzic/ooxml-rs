# PR #996 レビュー（Opus, round 2）

対象: fix/docxjs-965-colour-case @ 5b2d08977f1fc2f7880d53e58aa4a257b99c4dde

## 結論（先に）
round 1 の M1・M2・m1 はすべて解消した。`Color::Hex(HexColor)` の `HexColor` はフィールドが非公開で、crate 内の構築箇所は
`Color::hex` の 1 か所だけ（検査済みのバイトだけを入れる）。`Default`・`From`・serde の derive・`unsafe` は無い。
`#[non_exhaustive]` で workspace のビルドは壊れない。新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`HexColor([u8; 6])` はフィールド非公開（`format.rs:62`）。`HexColor(` の構築は `format.rs:76`（`Color::hex` の中、
  `is_ascii_hexdigit` の検査後）だけ。derive は `Clone, Copy, Debug, PartialEq, Eq, Hash` のみで、外から値を作る経路は無い
  （`Default`・`From`・`Deserialize` 無し、`ooxml-docx` に serde 依存も `unsafe` も無い）。`Copy` でも中身を書き換える API は無い。
  外部から `HexColor([b'G'; 6])` を作る doctest（`compile_fail`）が通る。
- M2: 解消。不正な色（NUL を含むものも）を作れないので、拒否の前に書き込む経路が無くなった。wasm の plan 経路では、色はすべて
  `plan.rs:1128` の `color()` → `Color::hex` を通り、拒否は変換の段階（文書に触る前）で起きる。`build` は base を `&[u8]` で受け、
  `Err` ではバイトを返さない。既存の `refused()` テスト（`color: "red"`、`"xxx"`、`"12"`、`"#ff0000"` など 6 件）は
  blank と読み込んだ base の両方で、コードとパスと base 不変を確かめていて、通る。
- m1: 解消。`Color` の doc と ADR-0038 の note に、`#[non_exhaustive]` と「等価性は表記の比較」が書かれた。
  `hex_colour_constructor_is_the_only_way_and_validates` が `ff0000`≠`FF0000`≠`Rgb(255,0,0)` を固定する。

## Findings
なし。

## 確認したこと（問題なし）
- `cargo check --workspace --all-features --all-targets`: 通る（bindings/python、ooxml-docx-wasm、examples/manual_check、xtask を含む）。
  workspace 内で docx の `Color` を match する箇所は無い（`Color::Rgb` の構築だけ）。
- `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2`: すべて通る（`HexColor` の compile_fail doctest を含む）。
- `bash packages/docx/build.sh` と Node テスト（`packages/docx/test/*.test.mjs`、`docxjs/*.test.mjs`）: 160 件すべて pass。
- 上流一致: JS の `hexColor`（`normalize.mjs:52`）が `#` を 1 つ外し、Rust 側は 6 桁の ASCII hex をそのまま書く。
  JS・wasm の経路に大文字化は残っていない（`to_ascii_uppercase`／`toUpperCase`／`from_str_radix` 無し）。
- ADR note: 対象の経路の列挙（run `color`、`bdr`、`shd`、`pBdr`、表・行・セルの罫線と網掛け、docDefaults と style の `rPr`）は、
  `color()` の 3 つの呼び出し元（`plan.rs:1144`、`1149`、`1193`）と合っている。スコアボード（41 of 43）は CI の docx-JS ジョブで確かめる。
- 干渉: 同じファイルに触る open PR は無い（#993 はマージ済み）。`git merge-tree` で main と衝突しない。
- CI（レビュー時点）: `changes` pass、Rust の test/clippy/codegen、DOCX package、docx-JS harness、Python binding、python-docx、libreoffice は pending。
  マージ前に全緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
