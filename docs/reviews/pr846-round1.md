# PR #846 レビュー（Opus, round 1）

対象: loop-du1 @ f0efd3b807779bc433a910e71b5376eb8af0775e

## 結論（先に）
plan v1 の型と検証、`inspect`/`build`、決定性、`created` の書き込み、blank base の移動、JSON Schema の
`--check` テスト、ADR note の Wasm size は、spec の受け入れ条件を満たしている（手元で `cargo test -p ooxml-docx-wasm --all-features`
21 件が緑、プローブ 18 本）。ただし PR の CI は Rust ジョブの最初の段（affected crate selection の self-test）で落ちており、
test・clippy・codegen が CI で一度も回っていない。converged: no（Major 1）。
`inspect` の numIds・bookmarks・page が空なのは dg13 に回した既定の判断なので、指摘に数えない。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認できたこと
- deny_unknown_fields は全 struct にあり、未知のフィールドと kind は入れ子（`decode` 経由の inline の中）でも
  `UnsupportedInUnit` と正しい JSON Pointer になる（`/a~1b~0c` のエスケープも正しい）。
- `ValueOutOfRange` は sz・ind.left・page.w の両側の境界でテスト済み。`HalfPoints::new` の範囲（1..=3276）と plan の範囲が
  一致しているので、`and_then` で値が黙って落ちることはない。
- `InvalidXmlChar` は plan のすべての文字列（U+FFFE も）で効く。`PlanTooLarge` と `BaseMismatch`（両方向と digest 違い）もある。
- `Err` のときは bytes を返さず、`base` は借用の `&[u8]` なので不変（構成上）。読み込んだ base に section 設定と段落を足す plan を
  2 回 build しても同一バイト（プローブ P10）。
- `SystemTime::now` は src に無く、grep テストがある。ooxml-docx の公開 API だけを使い、XML を直接触っていない。
- `plan.schema.json` は生成結果と一致（unit test が緑）。Wasm size（raw / gzip）は ADR note にある。

## Findings

### M1（Major）: PR の CI が `tools/ci-affected-crates.sh --self-test` で落ち、test・clippy・codegen が回っていない
- 根拠: `gh pr checks 846` の「test, clippy, codegen --check」が 33 秒で fail。ログは
  `crates/ooxml-docx/src/lib.rs: expected '-p ooxml-docx -p ooxml-robustness', got '-p ooxml-docx -p ooxml-docx-wasm -p ooxml-robustness'`。
  新しい crate が ooxml-docx の逆依存になったので、`tools/ci-affected-crates.sh:94` の期待値が古い。手元の `--self-test` でも同じ失敗を再現した。
- 修正案: 94 行目の期待値を `"-p ooxml-docx -p ooxml-docx-wasm -p ooxml-robustness"` にし、CI 全緑を確かめる。

### m1（Minor）: body 末尾の `w:sectPr` が無い base では、section 設定の無い plan まで `NoSectionProperties` で拒否される
- 根拠: `doc.rs` の `at(doc.format_section(0, &prepared.format), "/sections/0")` は無条件に呼ばれる。`format_section` は空の format でも
  path を引く前に `NoSectionProperties` を返す（`structure.rs:1428-1430`）。blank から `w:sectPr` を除いた base に段落 1 つの plan →
  `ERR NoSectionProperties /sections/0`（プローブ P1）。安全側だが、du13（`Document.load`）で正当な文書を拒む。
- 修正案: 直前のガードと同じ条件（`page`/`type`/`titlePage` のどれかがある）のときだけ `format_section` を呼ぶ。

### m2（Minor）: version の判定が `check_unsupported`/`check_json` の後にあり、version 2 の plan が `UnsupportedVersion` にならない
- 根拠: `{"version":2,…,"nums":[]}` → `UnsupportedInUnit /nums`、`{"version":2,…,"newThing":[1]}` → `InvalidPlan /newThing`（P2, P2b）。
  将来の plan を古い Wasm に渡したとき、呼び出し側が版の不一致を見分けられない。
- 修正案: `parse` で JSON を読んだ直後、ほかの検査より先に `version` を見る。

### m3（Minor）: apply 中に ooxml-docx が返すエラーの path が粗い
- 根拠: `rPr.font.ascii: ""` → `InvalidValue /sections/0/blocks/0/inlines`（P8）。どの inline のどのフィールドかが分からない。
  du-common は path を「plan への JSON Pointer」と定めている。
- 修正案: 空のフォント名など ooxml-docx が拒む値は plan 側で先に検査して正確な path を付けるか、`insert_runs` を inline ごとに呼ぶ。

### m4（Minor）: 移動した NOTICE の参照が古く、spike に残した blank.docx のそばに licence が無い
- 根拠: `crates/ooxml-docx-wasm/blank/NOTICE.md` は `../normalize.py` と `parts.txt` を指すが、どちらも
  `spikes/0038-docxjs/` 側に残っている。追記した文は句点が無い。`spikes/0038-docxjs/blank-base/blank.docx`（`ooxml-docx` のテスト用に残したコピー）
  の README は MIT notice に触れていない。
- 修正案: NOTICE のパスを `spikes/0038-docxjs/normalize.py` などリポジトリからのパスにし、spike の README に「licence は
  `crates/ooxml-docx-wasm/blank/NOTICE.md`」と 1 行足す。

### m5（Minor）: PR 本文に手書き変異の結果が無い
- 根拠: du-common「新しい検査ごとに変異を 1 つ用意し、テストが落ちることを PR 本文に書く」。PR 本文には手元で回したコマンドしかない。
- 修正案: 変異（例: `Number` の下限検査を外す、`check_json` の InvalidXmlChar を外す）と落ちたテスト名を PR 本文に足す。

### n1（nit）: `"kind": 5` が「missing field `kind`」になる
- 根拠: `tagged` は文字列以外の `kind` を「無い」と同じに扱う（P6b）。`check_json` の STRING_FIELDS に `kind` があるが、数値はそこを通る。
- 修正案: 文字列でない `kind` には「expected a string」を返す。

### n2（nit）: 後の unit への申し送り
- `PageInfo.margin` が `Vec<(String, i64)>` で、JSON では `[["top",1440],…]` になる。dg13 で `page` を埋めるときに `Margin` と同じオブジェクト形にする。
- `Margin` は 7 フィールドすべて必須だが、ADR §1 は load で省いたフィールドを base の値のまま残すとしている。du13 で `PageMargins` の扱いを決める。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 2）
