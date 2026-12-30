# PR #862 レビュー（Opus, round 1）

対象: loop-m1u14 @ 8036f711aadb5befdfce72849d009c5e6b87ebb9

## 結論（先に）
plan の JSON Schema は docx 側と同じ方式（`cfg_attr(test, derive(JsonSchema))`、schemars は dev-dependency、
`schema_file_matches_the_types` は docx と同一）で、Wasm の公開物は変わらない。Rust の deserialize と schema を
22 個のプローブで突き合わせ、「schema が拒否するのに Rust が通す」ものは無かった。逆向きの差は `parse`/build 側の
検査で、正常系の normalizer 出力には現れない。--check と JS 検査は変異で落ちる。converged: yes。

## 確認したこと
- `cargo test -p ooxml-pptx-wasm --all-features --lib` ok。`node --test pptxgenjs-model/generated`: 84 pass
  （落ちた 1 件は esbuild バンドルの往復テストで、手元で build.sh を回していないため。PR と無関係）。
- schemars は `[dev-dependencies]`、impl は `#[cfg(test)]` だけ。`plan` は feature `pptxgenjs`（default）配下で、テストは既定で走る。
- 変異: `sz` の型の上限を変えて再生成しない → `schema_file_matches_the_types` が stale で落ちる。
  schema の `Number_100_400000.maximum` を 1000 に → model テスト 8 件が落ちる（normalizer の出力を実際に検査している）。
  `pptxgenjs-option-contracts.mjs` のキーを変えて再生成しない → `generate-compat-table.mjs --check` が exit 1。
- normalizer → build の経路は `fixture()` の `build` フック 1 か所だけで、そこに `validatePlan` が入っている（全出力を検査）。
- main のテストは消えていない・弱めていない（diff は追加だけ、既存 assert の変更なし）。未コミットの e2e 変更を捨てた判断は、
  タスク範囲（schema・互換表・JS 検査）に e2e が含まれないので妥当。
- プローブ（Rust `parse` / JS `validatePlan`）: base 欠落・hidden 欠落・未知キー・enum 外・範囲外・小数・
  `sections: null`・`slideNumber.body: null`・`wrap` に object・adj の 3 要素・Fill/Shadow の 2 variant は両方拒否。
  `notes: null`・`bullet: null` は両方通す。

## Findings
### m1（Minor）: 互換表の --check が CI で走らない
- 根拠: `packages/pptx/test/ci-node.sh` は `pptxgenjs-*` のうち model と e2e しか実行せず、新しい
  `pptxgenjs-generated.test.mjs` は CI で一度も走らない。PR 本文は CI への追加を提案しているだけ。
- 修正案: follow-up で ci-node.sh（.github でなく package 側のスクリプト）に `node "$test_dir/generate-compat-table.mjs" --check` を足す。

### m2（Minor）: schema が通し `parse`/build が拒否する差が ADR note の列挙より多い
- 根拠: プローブで schema ok・Rust 拒否になったもの: `placeholder.idx = 4294967296`（schemars の `format: uint32` に maximum が無く、
  検証器も `format` を見ない）、XML 1.0 禁止文字（`check_json`）、`version: 2`。build 側で拒否: `kind` の未知値、`rgb` の非 hex。
  ADR-0037 note は「version・digest・timestamp・link の排他」だけを挙げる。
- 修正案: note に「整数型の上限（u32/usize）、XML 文字、kind、色の hex も parse/build 側」と書き足す（または Number 型に寄せる）。

### n1（nit）: 検証器は object を常に `additionalProperties: false` として扱い、`format` を無視する
- 現在の schema では全 struct が `deny_unknown_fields` なので結果は同じ。コメントに前提を 1 行書くとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
