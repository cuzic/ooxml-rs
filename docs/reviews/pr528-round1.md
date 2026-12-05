# PR #528 レビュー（Opus, round 1）

対象: test/xlsx-oracle5-libreoffice @ 429a36e7ced4c313d2833048a31d4448bbcf6402

## 結論（先に）
#292 Phase 1。workflow は `workflow_dispatch` だけ（inputs なし）、`permissions: contents: read`、main でだけ走る（`if: github.ref == 'refs/heads/main'`）、checkout は `persist-credentials: false`、action の pin・LibreOffice の版・SHA-256・locale・TZ は既存の `libreoffice-check.yml` と同じ。外から来た値はシェルに入らない（`run:` は `env` の定数と `RUNNER_TEMP` だけ）。スクリプトは stdlib だけで、`subprocess.run` は引数のリスト（shell なし）、FODS は expat で読み、`StartDoctypeDeclHandler` などで DTD を拒否（UTF-8/UTF-16 の負のテストあり）。converged: yes。

## Open questions への回答
1. 期待する FODS の式の文字列は、最初の dispatch で確かめる。違えば FAILED の artifact から直す（Phase 2 の前に修正 PR）。
2. `MacroSecurityLevel` 2 は LibreOffice の「高」（3 は「最高」）。Issue の high に合う。
3. 負のテストをスクリプト内の self-test にしたのは可（CI でも先に走る）。
4. Rust・poppler・フォントの手順を省いたのは可（この oracle は使わない）。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
