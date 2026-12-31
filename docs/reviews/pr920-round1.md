# PR #920 review — round 1

Refs #753。対象 head は a45f5f5a。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

## 確認したこと

- 変更は `tools/` と `docs/testing/` だけで、ライブラリ本体と CI には触れていない。
- ランナー v2 の動き:
  - PR モードと FULL モードの両方で `cargo test -p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --tests` を回す。範囲は owner の決定（2026-12-30、統合テストを含める）どおり。
  - `cargo test` がテストバイナリをクレートのディレクトリで動かすので、コミット済みの proptest-regressions が再生される。種は `PROPTEST_RNG_SEED` で固定している。
  - 変異なしのベースラインも同じ条件で通る。
- v1 の結果の扱い:
  - v1（`--lib` だけ）で殺した変異は、テストの上位集合である v2 でも殺す。そのため v1 の結果を残すのは正しい。
  - v1 で生き残った変異、timeout、unviable は、v2 で測り直している。
- main の取り込みで行番号がずれた変異は、同じファイル・同じ変異・同じ出現順で名前を付け替えた。150 個すべてが一意に対応している。
- `tools/mutation-parity.sh`（part 1）は、part 2 の見出しから後ろを上書きしないように変えた。
- 取りこぼし（FULL では殺し、PR では殺さない変異）は 0 件。PR の CI の縮小は、この標本では検出力を落としていない。
- 両方で生き残った 16 件のうち 4 件は、#867/#872 で等価かほぼ等価と判断したものと同じ:
  - `commit.rs:70`
  - `identities.rs:296`
  - `tab_color.rs:33`
  - `grid.rs:1309`
- 残る 12 件と、part 1 の proptest の種の欠陥は、別の Issue で扱う（Open questions への回答）。
