# PR #919 レビュー（Opus, round 1）

対象: loop-m1u18 @ e400150913fc237a5bdba865a30da33be422be33

## 結論（先に）
`PictureCrop` の i32 化、Rust（ooxml-pptx・wasm）の向かい合う辺の合計検査、JS の範囲検査はどれも正しい。
負値を含む合計の境界（ちょうど 100000、i32 の両端、飽和加算）にテストがあり、拒否はすべて Err ⇒ byte-identical を確かめている。
python-pptx の e2e も CI で負の `crop_*` を読み戻して通っている。converged: yes。

## 前ラウンドの解消状況
初回ラウンドのため無し。

## 確認したこと
- 公開 API: `PictureCrop` の呼び出し元は `svg_tests.rs`、`tests/pictures.rs`、`ooxml-pptx-wasm/src/deck.rs` だけ。Python バインディングは crop を公開していない。ADR-0012 §4 の note と ADR-0037 unit 12 の「既知の差」(1) を更新済み。
- `crates/ooxml-pptx/src/write/picture.rs:441-446`: `saturating_add` は正側の溢れを `i32::MAX`（≥100000 で拒否）、負側を `i32::MIN`（真の和も 100000 未満で受理）に丸めるので、真の和での判定と一致する。
  手書き変異: `wrapping_add` にすると `(i32::MAX, 0, 1, 0)`、`>=` を `>` にすると `(100001, 0, -1, 0)` が `svg_tests.rs:218-243` で落ちる。
- `crates/ooxml-pptx-wasm/src/deck.rs:232-236`: 辺は i64 のまま i32 の範囲に収まるので、和は溢れない。`as i32` も範囲検査後で安全。辺ごとの範囲外は和の判定より前に `…/crop/l` で返る（`tests/media.rs` の `l=2147483648, r=-2147483648`）。
- `packages/pptx/src/pptxgenjs/normalize.mjs:303-306`: NaN と ±Infinity は範囲比較で弾かれる。`l + r < 1e5` は、この大きさなら double で正確に計算できるので、負値でも #903 の m2 の意図どおりに判定できる。
  cover と contain の分岐は `src/gen-xml.ts:47-66` と同じ式になっている（cover は常に非負）。範囲検査を外す変異は、model テストの `fail('INVALID_VALUE', 'sizing', …)`（呼び出し時の throw を確認）で落ちる。
- `cargo test -p ooxml-pptx -p ooxml-pptx-wasm` は手元で全件通過した。CI も全緑で、PPTX package tests（python-pptx の e2e を含む）と pptx T3 read-back も通っている。

## Findings
### n1（nit）: ooxml-pptx 単体に、負の crop を受理して書くテストが無い
- 根拠: 受理側は `crates/ooxml-pptx-wasm/tests/media.rs:235`（`signed_crop_extremes_are_written`）だけで確かめている。`crates/ooxml-pptx/tests/pictures.rs:565` は正の値だけを使う。wasm は逆依存なので CI では検出できる。
- 修正案: 任意。`pictures.rs` の layout テストの crop に負の辺を 1 つ混ぜる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）
