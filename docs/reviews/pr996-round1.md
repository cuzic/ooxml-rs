# PR #996 レビュー（Opus, round 1）

対象: fix/docxjs-965-colour-case @ a7df30c1c72b0c58dbe2b15495afe9bc69c0336d

## 結論（先に）
JS からの経路は正しい。`normalize.mjs` の `hexColor` が `#` を 1 つ外して `^[0-9a-fA-F]{6}$` で検査し、
`Color::hex` も 6 バイトの ASCII hex だけを受けるので、上流 docx 9.21.0 の `hexColorValue`/`hexBinary(…, 3)`
（6 桁のみ、3 桁は不可、`auto` は素通し、大文字小文字は変えない）と一致する。
ただし、新しい `Color::Hex([u8; 6])` は中身が公開されたタプルバリアントで、Rust の呼び出し側は検査を通らずに作れる。
そのため `Ok` のまま不正な `w:val` を書き（M1）、NUL では `Err` なのに出力が変わる（M2）。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings
### M1（Major）: `Color::Hex` を直接作れば、不正な色が `Ok` のまま XML に入る
- 根拠: `crates/ooxml-docx/src/format.rs:49` の `Hex([u8; 6])` は公開フィールドで、`lexical()` はバイトをそのまま文字にする。
  プローブ（一時テストで、`poi-table-alignment.docx` に `insert_paragraph_with`、`RunFormat.color = Prop::Set(Color::Hex(..))`）:
  `*b"GGGGGG"` → `Ok`、`<w:color w:val="GGGGGG"/>`。`*b"#ff000"` → `Ok`、`w:val="#ff000"`。`*b"a<&\"b>"` → `Ok`、
  `w:val="a&lt;&amp;&quot;b>"`（エスケープはされるが ST_HexColor に反する）。どれも再オープンでは検出されない。
  `Shading`/`Border` の `color`/`fill` も同じ `lexical()` を通る。既存の `Rgb(u8,u8,u8)` は構造上、不正値を作れなかった。
- 修正案: 検査済みであることを型で保証する。例えば `Hex(HexColor)` にしてフィールドを非公開にし、`Color::hex` だけで作れるようにする
  （または `Hex` を非公開の表現にする）。不正なバイトで `Color::Hex` を作れないことをテストで確かめる。

### M2（Major）: `Color::Hex` に制御文字が入ると `Err` を返すが、出力がバイト単位で同一にならない
- 根拠: 上と同じプローブで `[0xFF, 0x00, b'a', b'b', b'c', b'd']` → `Err(Core(InvalidXmlChar { ch: '\0', offset: 2 }))`。
  その後の `to_bytes()` は呼び出し前の `to_bytes()` と違う。比較として、テキストに NUL を入れた `insert_paragraph_with` の拒否では同一になる
  （`identical=true`）。色の値は途中の段階まで検査されないので、拒否の前に何かが書き込まれている。
- 修正案: M1 の修正で作れなくなる。残す場合は、書き込みの前に色を検査し、このケースで `Err ⇒ byte-identical` を確かめるテストを付ける。

### m1（Minor）: 公開 enum へのバリアント追加と、等価性の意味が文書に無い
- 根拠: `Color` は `#[non_exhaustive]` ではなく、`Hex` の追加は外部の網羅的な `match` を壊す（workspace 内に `docx::Color` を match する箇所は無く、
  `bindings/python` が使うのは xlsx の `Color` なので、ビルドへの影響は無い）。また、派生した `PartialEq`/`Hash` では
  `Hex(*b"ff0000")`、`Hex(*b"FF0000")`、`Rgb(255,0,0)` がすべて互いに異なる。現在これを比較に使うコードは無く、
  run の色が同じかどうかの判定（`format.rs:985`）は lexical 表記を大文字小文字を区別せずに比べているので、挙動は正しい。
- 修正案: ADR-0038 の note（または `Color` の doc）に、公開 API の破壊的変更であることと、等価性は表記の比較であることを 1 行書く。

## 確認したこと（問題なし）
- `Color::hex` の拒否: `#ff0000`、`fff`、`ff00gg`、`ff00 0`、`ff0000 `（7 バイト）、`é1234`（バイト数 6 で非 ASCII）、全角数字。すべて `None`。
- wasm の `color()` は、`auto` を先に処理してから `Color::hex` に渡す。`#` は JS 側（`normalize.mjs:52-58`）で外す。上流も `#` は 1 つだけ外す。
- `cargo test -p ooxml-docx-wasm --all-features`（test-threads=2）はすべて通る。CI の DOCX package tests と docx-JS harness は pass。
  レビュー時点で、Rust の test/clippy/codegen と Python binding は pending。
- 干渉: #993 も `docs/adr/0038-docxjs-compatible-api.md` に触れる（post-acceptance note の末尾で衝突する可能性がある）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 0）
