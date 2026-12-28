# PR #741 レビュー（Opus, round 2）

対象: ci/pr-scope @ ae9274257af628a1b09f503c5d710984ff646f06

## 結論（先に）
M1 は直った。`docs/`・`spikes/`・`*.md` の変更は、そのパスを文字列として含む workspace メンバーの `.rs` を走査して対象に加える。
round 1 で挙げた 4 つの読み手は、どれも一時コミットのプローブで所属クレート（と逆依存）が選ばれる。m1・n1 も反映済み。
新しい Blocker/Major はない。誤検出（docs だけの PR で余計なクレートが回る）はあるが安全側。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。一時コミットで各ファイルに 1 行足し `tools/ci-affected-crates.sh HEAD~1`:
  - `docs/adr/0014-…md` → `-p ooxml-bench -p ooxml-robustness -p ooxml-xlsx -p ooxml-xlsx-wasm`
  - `docs/adr/0018-…md`（`locations.rs:614` の `include_str!`）→ 同上
  - `docs/adr/0015-…md`（`xtask/src/main.rs:261`）→ `-p xtask`
  - `spikes/pptx-phase1/results/chain-633.txt` → `-p ooxml-bench -p ooxml-pptx -p ooxml-pptx-wasm -p ooxml-robustness`
  `--self-test` に 0014 と chain-633 の 2 件が入った。変異（`affected.update(rust_readers(documents))` → `pass`）で self-test が落ちることを確認。
- m1: 解消。common に `'.cargo/**'`。
- n1: 解消。`Cargo.lock` の行に gitignore 済みのコメント。

## 確認したこと（問題なし）
- 偽陰性: workspace メンバーの `.rs`（spikes 除く）で `docs`・`spikes`・`.loop`・`packages` を含む文字列リテラル、`read_dir`、`join("../..")` を grep。
  docs/spikes を読むのは上の 4 か所だけで、いずれもファイル名まで書いたリテラル（`concat!`/`include_str!`）。
  ディレクトリ単位で読むもの（`join("../../docs/adr")` 型）や `format!` で名前を組み立てるものは現状ない。
  `read_dir` はすべて `reference/` 以下（`--workspace` 側）か一時ディレクトリ。
- `../` 付きの相対パスは、リポジトリ相対のフルパスを部分文字列として必ず含むので、フルパスの needle だけで拾える。
- `reference/**/PROVENANCE.md` は `.md` 判定が先に当たり documents 側に入るが、読み手の xtask は `dir.join("PROVENANCE.md")` で組み立てる。
  これは round 0 からの挙動で、毎回回る `cargo xtask codegen --check` が検証するので問題ない。
- 性能: 全 docs/spikes（1057 ファイル）を一度に変えた最悪ケースで 4.4 秒（負荷平均 11.6、大半は `cargo metadata`）。一致したら `break` する。
- クォート: 出力は `-p <name>` の並びで、`TEST_ARGS` 経由の `read -ra` に渡る。パスは `-z` と `fsdecode`/`fsencode` で扱い、空白や非 UTF-8 でも壊れない。
- この head の CI（run 52191510054）は全ジョブ緑。同じファイルに触る他の open PR はない。

## Findings

### n1（nit）: doc コメントやリンクによる誤検出
- 根拠: ルートの `README.md` だけの変更で `ooxml-core` を含むほぼ全クレートが選ばれる（`crates/ooxml-core/src/lib.rs:17` の `see README.md`）。
  `docs/adr/0001-…md` だけの変更で xlsx 系が選ばれる（`crates/ooxml-xlsx/src/lib.rs:9` の ADR リンク）。
  安全側の誤りで、docs PR の時間が少し延びるだけ。対応は不要。

### n2（nit）: `source.parent` からの相対パスの分岐を self-test が覆っていない
- 根拠: `or any(… relpath(path, source.parent) …)` を `or any(False …)` に変えても self-test は通り、0018 のプローブ結果も変わらない
  （クレート外のパスはフルパスの needle で拾えるため）。効くのはクレート内の `.md` をサブディレクトリから相対で読む場合だけ。
- 修正案（任意）: 使う場面が無ければ分岐を消すか、クレート内の `.md` のケースを self-test に足す。

### 残るリスク（記録のみ）
ファイル名を実行時に組み立てて docs/spikes を読むテスト（`format!("docs/adr/{n}")`、ディレクトリの走査）を将来足すと、この grep では拾えない。
needle は変更ファイルのフルパスなので、ディレクトリだけをリテラルで書いても一致しない。そうしたテストを足すときは、スクリプトにディレクトリ接頭辞の一致を足し、`--self-test` にケースを足すこと。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
