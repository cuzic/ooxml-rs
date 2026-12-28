# PR #741 レビュー（Opus, round 1）

対象: ci/pr-scope @ 7e36c411c858e343fdd53479319f1ded1aa8cb14

## 結論（先に）
concurrency、push 時の全範囲実行、paths-filter の各フィルタ、逆依存の閉包（dev 依存込み）、diff 失敗時の `--workspace` はどれも正しい。
ただし `docs/**` と `spikes/**` を「テスト不要」として飛ばす例外が、それらのファイルを読むテストの存在を見落としている。
ADR だけの PR で ooxml-xlsx・xtask のテストが飛び、壊れたまま main に入る。converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（問題なし）
- `concurrency`: PR は番号ごとに取り消し、push は `ci-<sha>` で `cancel-in-progress: false`。main の push が取り消されることはない。
- push では `changes` の paths-filter が skip され、各ジョブの `if` が `github.event_name == 'push' ||` で真になる。check の `cargo test` も push では `--workspace`。
- PR の checkout は `fetch-depth: 0`（式 `push && 1 || 0` は PR で 0）。`origin/main...HEAD`（HEAD は merge ref）は PR の差分だけになる。diff が失敗すれば `--workspace`（安全側）。`cargo metadata` の失敗は step の失敗になる（黙って skip しない）。
- 閉包: `resolve.nodes[].dependencies` は dev・build 依存を含む。手書き変異（`while pending:` → `while False:`）で `--self-test` が `crates/ooxml-docx/src/lib.rs: expected '-p ooxml-docx -p ooxml-robustness', got '-p ooxml-docx'` で落ちることを確認。
- crate 外を読むテスト（`include_bytes!`/`CARGO_MANIFEST_DIR/../..`）を grep: `reference/**` は `--workspace`、`ooxml-robustness` の `../../ooxml-xlsx/tests/images/*.png` は xlsx の逆依存として拾われる。xtask が読む `crates/ooxml-pptx/template`・`reference/**/PROVENANCE.md` は毎回回る `pptx-template --check`・`codegen --check` の側。
- paths-filter: ooxml-xlsx/pptx/docx/wasm の path 依存は core/schema だけで common に入っている。python の path 依存（core・xlsx・docx・pptx）と `ci/check_manifest.py ../../Cargo.toml` も網羅。packages/ のテストが読む fixture は `reference/fixtures/xlsx/**` だけ。
- main との関係: main に入った `CARGO_PROFILE_DEV_OPT_LEVEL: "1"` と `cargo check -p ooxml-xlsx --tests` とは `git merge-tree` で衝突なし。マージ後は main の step が残り、env は絞った `cargo test` にも効く。同じファイルに触る他の open PR はない。
- この PR の CI（run 52181776981）は全ジョブ緑。

## Findings

### M1（Major）: `docs/**`・`spikes/**` だけの PR で、それらを読むテストが飛ぶ
- 根拠: `classify` は `docs/`・`spikes/`・`*.md` を無条件に `continue` するが、次のテストがそのファイルを読む。
  - `crates/ooxml-xlsx/tests/allowed_diff.rs:56` が `docs/adr/0014-xlsx-phase4-range-features.md` の §2 の表を `ROWS` と突き合わせる
  - `crates/ooxml-xlsx/src/locations.rs:614` が `include_str!("../../../docs/adr/0018-xlsx-phase7-structural-edits.md")`
  - `xtask/src/main.rs:261` が `include_str!("../../docs/adr/0015-docx-phase3-review-features.md")` の表を `CUSTOM_XML_STORE_NAMESPACES` と突き合わせる
  - `crates/ooxml-pptx/tests/resolve.rs:157` が `spikes/pptx-phase1/results/chain-633.txt` を読む
  プローブ: 一時コミットで `docs/adr/0014-…md` と `spikes/pptx-phase1/results/chain-633.txt` をそれぞれ変え、`tools/ci-affected-crates.sh HEAD~1` → どちらも空（`cargo test` を飛ばす）。
  ADR への post-acceptance note の追記は AGENTS.md が求める日常の作業で、表の行を足すだけで上のテストは落ちる。PR では緑のまま main で初めて落ちる。
- 修正案: 例外で飛ばす前に、そのパスを文字列として含む workspace メンバーの `.rs` があればそのメンバーを対象に加える（実行時に走査すればよく、手書きの表は不要）。`--self-test` に `docs/adr/0014-…md → -p ooxml-xlsx …` と `spikes/pptx-phase1/results/chain-633.txt → -p ooxml-pptx …` の 2 件を足す。

### m1（Minor）: paths-filter の common に `.cargo/**` が無い
- 根拠: `.cargo/config.toml` は追跡されていて、スクリプトでは「所属なし → `--workspace`」になるが、paths-filter ではどのフィルタにも当たらず readback・node・python ジョブが skip される。今は alias だけだが、`[profile]`・`rustflags`・`[env]` を足す変更で食い違う。
- 修正案: common に `'.cargo/**'` を足す。

### n1（nit）: `Cargo.lock` は `.gitignore` 済み
- `Cargo.lock` のパターン・自己テストのケースは実際には発火しない（害はない）。依存の新リリースによる破損は PR では見えず main の push で初めて出る点は、今回の方針（main 失敗時は Issue）で受ける前提でよい。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）
