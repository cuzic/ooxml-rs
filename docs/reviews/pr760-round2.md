# PR #760 レビュー（Opus, round 2）

対象: test/mutation-parity @ 7de5121d90ce3e33be19f0c3048cfc6207094f84

## 結論（先に）
M1 は直った。PR モードは #739 手順 7 が挙げる 6 つの `OOXML_J*_CASES` を、既定値のちょうど 1/4 に設定する。
6 つとも名前が一致し、PR 列の lib テストが実際に読む。
m1〜m5 と n1 も直っており、m3 で足したものはすべて `cfg(test)` の内側にある。
新しい指摘は Minor が 1 件で、proptest-regressions の掃除が利用者のコミットしていない変更を黙って消す。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`mutation-parity-run.py` は J0/J1/J2/J3/J3C を 256→64、J2B を 500→125 にし、FULL では既定値を明示する。
  既定値はコードと一致する（`oracle1.rs:1248` J0=256、`normalized.rs:72`/`history.rs:879` J1=256、`history/across.rs:626` J2=256、`oracle1.rs:1241` J2B=500、`compaction.rs:226`/`fast.rs:256`/`truncate.rs:443` J3=256、`bisim.rs:21` J3C=256）。
  名前の綴りはすべて一致する。どの関数も `proptest_config` から呼ばれる。J3 と J1 の 2,000/20,000 の既定値は `#[ignore]` のテストのもので、道具は `--ignored` を付けないので関係しない。
  `OOXML_PR_MODE` を読むテストがまだ無いことは、道具と報告に TODO として書いてある。
  J2A と J2D（千分率の倍率）、`OOXML_RENAME_BYTES_CASES` などは設定しないが、#739 手順 7 の一覧（J0、J1、J2、J2B、J3、J3C）に入っていないので、仕様どおり。
- m1: 解消。fake バイナリで確かめた。`test a::b ... FAILED` を出して 101 で終わると `1`（殺傷）、FAILED 行なしで 134 で終わると `2`（エラー）になる。
  EOF まで読んでから判定する。殺傷の後は `killpg` するが、`killed` は 1 のまま。
- m2: 解消。`own()` は `catch_unwind` の外にある。
- m3: 解消。`every_mutant_enum_is_registered` は通る。`src/` に未登録の `enum ProbeMutant { A }` を置くと
  `enum ProbeMutant is not registered with named_mutant!` で落ちた（テストは実行時に `src/` を読むので再ビルドは不要。プローブは消した）。
  `prefilter_mode` モジュールは `#[cfg(test)]`（`scan.rs:389`）で、`MODE` の既定値を env から取る変更も、`except [On, Off]` のマクロ拡張もその内側にある。
  `mutant_env` と `mutant_hooks` は `lib.rs:83-86` で `#[cfg(test)]`。`scan.rs:265-275` の本番経路は `#[cfg(not(test))]` で `true` のまま。本番のふるまいは変わらない。
  閉じ括弧の探し方を `min` に直したのは正しい（`mod` の中の enum で、先に top-level の `\n}` を拾う誤りを防ぐ）。
- m4: 解消。見出しと 2 件の説明（「PR でも専用テストを残す」）が直っている。
- m5: 解消。tsv の 1 行目に SHA と `-dirty` を書き、一致しないと止まる。`MP_FORCE=1` で上書きできる。
- n1: 解消（コメント）。

## Findings

### m1（Minor）: proptest-regressions の掃除が、利用者のコミットしていない変更と新しい seed を黙って消す
- 根拠: `mutation-parity-run.py` は run ごとに `git checkout -- crates/ooxml-xlsx/proptest-regressions` と `git clean -fd -- …` を実行する。
  プローブとして、`journal/tests/bisim.txt` に 1 行足し、追跡外の `journal/new.txt` を置いてから runner を 1 回回した。どちらも跡形なく消えた（`git status` は空）。
  コミット済みのファイルは checkout で戻るので消えない。staged の変更も index から戻るので残る。
  消えるのは、作業ツリーで見つけたばかりでまだコミットしていない regression seed。
  道具は利用者の checkout（スクリプトの親ディレクトリ）で動き、m5 の `-dirty` は印を付けるだけで止めない。
- 修正案: 開始時に `git status --porcelain -- crates/ooxml-xlsx/proptest-regressions` が空でなければ止める（1 行）。

## 確かめたこと（スポット）
- `heavy.sh` 経由の opt-level 1 の lib テストバイナリで、`OOXML_MUTANT=Mode::MissesQuoted` と PR モードの env（J* = 64、J2B = 125、`OOXML_PR_MODE=1`）で `sheet_ops` を回した。
  - `scan_prefilter_tests` の 4 本が本物の assert で落ちた（`:295` `the_prefilter_is_not_vacuous` の `'my sheet'!A1`、`:310`、`:322`、`:390`）。
  - `copy_sheet_tests::mutant_*_is_killed` の 6 本は `own()` で panic し、6 行とも skip ログに入った（殺傷に数えない）。
  - `scan_prefilter_tests::mutant_prefilter_*_is_killed` は `own()` を呼ばないが、`with_mode` が Off と自分の変異を立てるので env の変異の影響を受けず、緑のまま。生き残り側にも殺傷側にも誤りは出ない。
- 登録テスト: `all_variants_are_listed` 10 本と `every_mutant_enum_is_registered` が緑。
- 全件の実行（`tools/mutation-parity.sh`）は回していない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
