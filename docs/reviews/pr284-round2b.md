# PR #284 レビュー（Opus, round 2、独立した 2 本目）

対象: impl/xlsx-ej-j3b @ 53438d443632115fde15afbd8072079df0889933

`docs/reviews/pr284-round2.md` は、このレビューの実施中に別の経路（Codex が記録した Opus の結果）で
先に入った。上書きせず、こちらは別ファイルにする。プローブと変異はこちらで独立に行った。

## 結論（先に）

M1 は挙動で解消を確認した。panic した呼び出しの後の `current_seq()` は常に settle 後の seq で、
壊れていない Journal の `truncate` はそれを必ず受理する。oracle 8 は各生成器 2,000 件で通る。
converged: **yes**（Blocker 0 / Major 0）。

## 前ラウンドの解消状況

- **M1: 解消。** プローブ（コミットしていない）の結果は下。`current_seq` を `next_seq - 1` に戻す変異は
  `current_seq_after_a_panicked_call_is_the_settled_seq` で落ちる（2 ≠ 1）。
- **m1: 解消。** PR 本文の U8 節はコードと一致する（`mod journal;` は非公開、`truncate`/`current_seq` は
  `pub(crate)`、公開 facade と公開エラーは U8 が ooxml-xlsx に足す）。
- **m2: 解消。** `sheet_ops()` の 10 件と `splice_ops()` の 6 件は（保存なしの実行で）すべて受理され、
  `calcs` は 0 → 6 件に増える。切った op の calc record を replay の後に戻す変異は
  `the_calc_records_of_cut_sheet_ops_are_dropped` と
  `cutting_sheet_ops_at_every_boundary_equals_never_taking_them` の両方で落ちる。
- **n1: 解消。** `Frozen` に raw_input・ids・maps・calcs・carried・commit_mark・epoch・dead_fx_changed が入った。
- **n2: 解消。** PR 本文の Open questions に「合成の変異、retain と split_off の削除は等価」とある。
- **n3:** J3e へ送り（合意どおり）。

## M1 のプローブ

2 つの Base（`sheets::book`、`splice::base`）で、keyed write、書き戻し、`write_cells`、splice、行列の構造操作、
sheet の add/rename/delete/move、barrier（`merge_clearing`）のそれぞれに panic を注入した。
注入点は到達できる `ApplyStep` すべてと、splice の 2 段目、r2 の restore（log に積んだ後の panic）。
restore の panic は書き戻しと `write_cells` で（下の「連続 3 回」では keyed write でも）起こした。
splice・構造・sheet・barrier では restore の panic は起きていない（apply 中の panic で確かめた）。

各組で次を行い、`replay::tests::same`、echo ends、`observe`（正規化読み、keys、全 echo、tracked、seq）、
保存バイトを、その op を受けていない Journal と比べた。すべて一致した。

- panic → `begin = current_seq()` → 書き込みと同じ op → `truncate(begin)`
- `begin` を panic する呼び出しの**前**に取り、書き込み → panic → `truncate(begin)`
- 連続 3 回の panic、トランザクション内での再度の panic（restore が起きる場合）
- 保存の直後、`truncate` の直後、op が 1 つも無い Journal（`begin = 0`）、panic の後に保存も panic
- `truncate(current_seq())` は、書き込み前（一部の組）と commit mark のどちらでも `Ok`
- settle の replay が panic した場合は `broken`。このときだけ `truncate(current_seq())` は
  `Broken { at }` で拒否され、`truncate(at)` で Base に戻る（文書どおり）

## Findings

### m1（Minor）: `cut_everywhere` は受理と record の削除を確かめていない

- 根拠: tests/truncate.rs の `cut_everywhere` は `append` の結果を `let _ =` で捨て、`records_dropped` も
  最後に `let _ = records_dropped;` で捨てる。将来 op が拒否されるようになっても、テストは空振りのまま通る。
  今は全件受理されている（上記）。`pr284-round2.md` の R2 m1 と同じ指摘。
- 修正案: 受理を assert し、sheet op の呼び出し側で `records_dropped` を assert する。follow-up でよい。

## その他の確認結果

- oracle 8: release、`OOXML_J3_CASES=2000`、`journal::tests::truncate` 全体が 19 passed / 0 failed（82 s）。
  256 件では生成テスト 2 本で 7 s なので、件数の指定は効いている。20,000 件の ignored 2 本は回していない。
- main の取り込み `bcbab049` は `--remerge-diff` が空（手書きの衝突解消なし）。
- レビュー中に head が `1a59656a` へ進んだ。増分は `pr284-round2.md` と main の取り込みで、
  `--remerge-diff` は空、`crates/ooxml-xlsx/src/journal/` の差分は無い。プローブは `53438d44` で行い、
  `1a59656a` では再実行していない。CI の test/clippy/codegen ジョブは確認時点で pending。
- 干渉: #285（J3a）。後に入る方が「保存後に `set(k,y)`、`truncate(mark)` で record が再び echo する」を足す。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
