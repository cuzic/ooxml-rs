# PR #815 レビュー（Opus, round 1）

対象: test/pr-ci-oracle-scope @ 8985498eae537186a7f6e68c0233c5fe19e3e690

## 結論（先に）
main 側の FULL 実行、skip した 25 テストの代わり、PR モードでの kill の決定性、DT-8 の新しい行は、どれも挙動で確かめて問題はなかった。
PR モードの遅い kill（10 秒以上の 34 変異）は、生成器の件数をすべて 0 にしても固定テストか DT 行で死ぬ。
したがって parity 0 は proptest の種に頼っていない。指摘は Minor 2 件と nit 2 件だけ。
converged: yes。

## 前ラウンドの解消状況
round 1 なので無し。

## 確かめたこと

1. **main 側**: `on:` は `push: branches: [main]` と `pull_request` の 2 つだけ（merge_group・schedule・workflow_dispatch は無い）。
   `OOXML_FULL_ORACLES: ${{ github.event_name == 'push' && '1' || '' }}` は `check` ジョブの env にある。
   gate したテストを回すのは `check` の `cargo test` だけで、ほかのジョブは example と python オラクルなので env は要らない。
   `full_run()` は xlsx（`journal/tests/mod.rs`）と docx（`tests/common/mod.rs`）で同じ変数名・同じ判定（未設定・空・`"0"` は off）。
   手元でも `OOXML_FULL_ORACLES=` と `=0` は skip、`=1` は実行された（`the_structural_generator_draws_name_ops`: 57 drawn / 41 logged, 9.2 s）。
2. **skip した 25 テストの代わり**: 生成器ストリームで kill するテストの変異は、すべて PR でも回る固定テストか DT 行で殺される。
   - `ChartReadsStaleCache`、`CACHE_TABLE_NAME_NOT_DISPLAY_NAME`、`R3HandoffSeeded`、`ChainKept`、`StructuralStripsDropped`、`CalcDropped`: DT-11 と `oracle1/mutants.rs` の表にある固定テスト
   - `NoR2`、`CopyNoInheritance`: `history/across/table.rs`
   - compaction の 3 変異: `compaction.rs` の固定 scenario と `ledger_j3` の行
   - `FastRestoresOldestFirst`、`DropSeenRow`: DT-6
   skip した網羅テストが各ケースで見ていた不変条件も、PR で回るものが代わりに見ている。
   - in-place `rebuild()` で shadow がバイト一致し、`calcs` も変わらないこと: DT-3 の `replays()`（name・tab colour・sheet・table 行）と DT-2（barrier の全 kind）
   - P、述語、live save、新しく開いたものとの一致: oracle12 と oracle1 の proptest（1/4 の件数で残る）
   `structural.rs`（J2A）と `splice.rs`（J2D）の proptest は件数を減らしていない（PR 本文の「1/4」は J0〜J3C だけの話）。害は無い。
3. **proptest の種への依存**: parity 表で PR の kill に 10 秒以上かかった 34 変異を、自前の runner で調べた。
   条件は PR モード（`OOXML_FULL_ORACLES` 未設定）で、`OOXML_J0/J1/J2/J2B/J3/J3C/J2D/J2A_CASES=0`（生成器のケースを 0 件にする）。
   34 件すべてが死んだ（変異なしの基準実行は緑）。殺したのはすべて固定テストか DT 行だった。例:
   - `TextMemoDropsKept` と `ReplayUnderFreshArchiveId`: `read_counts::the_save_after_a_recover_takes_the_text_memo`
   - `ReuseDeadId` と `TableNoEpoch`: `dt3_structural_and_sheet_ops`
   - `Mode::*`: `scan_prefilter_tests`
   - `EmptyLogKeepsRestoredShadow`: `rebase::an_empty_log_save_after_a_truncate_to_the_mark_is_a_clean_base`
   したがって、PR 本文の「20 秒以上の kill は proptest の種しだい」は事実と違う（n1）。運に頼った parity ではない。
   12 秒以下で殺された 152 件は調べていない。
4. **DT-8 の新しい行**: 期待値を ADR と照らし合わせた。
   - refused copy と refused add: ADR-0018 §4.1 の名前重複（大文字小文字を区別しない）による拒否。oracle 13 で両 Journal が同じエラーを返す。
   - delete-with-nothing: ADR-0031 の post-acceptance note「delete はセッションが作ったシートだけ」に合う。
   - unforced full: ADR-0029 §1/§2 の「再描画した part は vouch できない」。期待値 (3, 1) の内訳は、L1 の save が full、L2 の 2 回の save は rename が Base に入った後なので vouch される。
   手で入れた変異 2 つで、該当の行が落ちることを確かめた（どちらも戻した）。
   - `can_rebase` の最後を常に `true` にする → `dt8_an_unforced_save...` が `(3, 0)` ≠ `(3, 1)` で落ちる
   - `check_new_name` の重複検査を消す → `dt8/paths/refused_copy` が `[1,0,0,1,0,0]` ≠ `[0,1,0,0,0,1]` で落ちる
   カウンタ（`OUTCOMES`、`FULL_OUTCOMES`、`COVER`）は thread-local なので、テストを並列に回しても行の判定は揺れない。
5. **docx t7**: `poi-bug59058` にしか無い `w:` 要素は `vanish`、`specVanish`、`webHidden`、`bdr`、`bidi`、`tcMar`、`gridSpan` など。
   このうち find の経路で特別に扱われるものは無い。`MarkHidden` は段落記号の経路で、`whole_text.rs` と `structure.rs` の固定テストが見ている。
   この fixture でしか通らない T7 の経路は見当たらない。ただし床の assert が PR で外れている（m1）。
6. **非テストコード**: 変わったのは `ci.yml`（3 行）、テストコード、`tools/mutation-parity*`、`docs/testing/` だけ。`src/` の本体は無変更。

## Findings

### m1（Minor）: t7 の床 `total.applied > 500` が PR モードで黙って外れる
- 根拠: `crates/ooxml-docx/tests/t7.rs` は、PR モードで `only = Some(writable() − poi-bug59058)` を入れる。
  一方、床は `if only.is_none() { assert!(total.applied > 500) }` なので、PR では評価されない。
  手元の PR モードでは `T7 total: applied 521` で、床は満たしているが検査していない。
  この床は、本番と参照の両方の分類器が同時に一致を失ったときや、needle 生成が壊れたときに落ちる唯一の検査。
  PR 本文の skip 一覧にも載っていない。
- 修正案: 床の条件を `OOXML_T7_ONLY` が未設定かどうかで判定し、PR の自動除外とは切り離す。
  PR でも `> 500`（今の余裕は 21）か、19 fixture 用の値で検査する。

### m2（Minor）: 生成器を変える PR は、網羅の床が main で初めて検査される
- 根拠: skip した 25 テストは、生成器のストリームと床（例: `logged >= 30`、`killed >= 10`）を見ている。
  `oracle1.rs` などの生成器の腕を足すとストリームがずれ、床を割ることがある（`table_renames` のコメントに 320→480 の前例がある）。
  そうした PR は PR CI では緑のまま merge され、main が赤くなる。
  `AGENTS.md` の完了の定義にも `OOXML_FULL_ORACLES` が書かれていない。手元の `cargo test` は既定で PR モードになったので、作者が気づく手段がない。
- 修正案（どれか 1 つで足りる）:
  - `journal/tests/**` の生成器（`*_case_s`、`GenOp`、`BGen`）に触れた PR では、CI の `OOXML_FULL_ORACLES` を `1` にする（paths-filter で）。
  - `AGENTS.md` の「完了の定義」に「生成器に触れたら `OOXML_FULL_ORACLES=1 cargo test -p ooxml-xlsx --all-features --lib` を手元で回す」と 1 行足す。

### n1（nit）: PR 本文の「20 秒以上の PR kill は proptest ループ」は誤り
- 根拠: 上の 3. のとおり、34 件すべてが生成器のケース 0 件でも固定テストで死ぬ。秒数は、固定テストが suite の後半で終わったことを表しているだけ。
- 修正案: PR 本文と `docs/testing/mutation-parity.md` の該当の文を、「遅い kill も固定テスト（生成器ケース 0 件で確認）」に直す。

### n2（nit）: `OOXML_FULL_ORACLES=0` でも「is not set」と表示される
- 根拠: `skip_in_pr` の eprintln と t7 の eprintln の文言。
- 修正案: 「is not 1」か「not a full run」に直す。

## 他の open PR
#816 も `journal/tests/mod.rs` に触れている。merge の順番によっては衝突しうる。
後から入る生成器テストには、`skip_in_pr` を付けるかどうかの判断が要る（m2 と関係する）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
