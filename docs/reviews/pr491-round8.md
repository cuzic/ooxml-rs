# PR #491 レビュー（Opus, round 8）

対象: perf/xlsx-journal-resolved-xf-cache @ 8284b0ca132e2ee68519466a8e98ef9fea314097

## 結論（先に）
main 取り込み（10721d32）の手書き解消と 8284b0ca のテストを確認した。commit.rs の import と
replay.rs の 2 行（`style_comparison.reset()` と `shadow_restored = false`）は正しく両方残っている。
state_diff.rs で revision を無視するのは妥当。無効化の漏れは見つからなかった。converged: yes。
ただし、既定の Rebase 保存では save 終了時の reset だけがキャッシュを守っている。この reset を
外すと出力が実際に変わる（CELL の cache が残り、`fullCalcOnLoad` が付かない）ことをプローブで再現した。
それを捕まえるのは white-box の assertion だけなので、Minor m1 としてエンドツーエンドのテストを求める。

## 前ラウンドの解消状況
- round 7: 指摘なし。fork での revision のコピー、`load` での 0 初期化、save と replay での reset は維持されている。

## 取り込みの確認（`git show --remerge-diff 10721d32`）
- commit.rs: main の import（`SavePolicy`, `RebaseHooks`, `WorkbookRebase`, `BaseSstCounts`, `BaseStyleCounts`）と、
  #491 の `StyleSeedCandidate` と `read_current_styles` の両方が残っている。`StyleComparison` は Journal の
  フィールド経由でだけ使われる。save 末尾の `shadow_restored = false`（成功時）と、終了時の
  `style_comparison.reset()`（Ok と Err の両方）は両立している。
- replay.rs: shadow を差し替えた直後に `reset()` と `shadow_restored = false` の両方がある。正しい。
- state.rs の registry-growth テスト: `STRUCTURAL_DROPS_REGISTRIES` を true と false の両方で回し、最後に false に戻す。
  hook は thread-local なので、テストの間で漏れない。

## state_diff の判定
`style_registry_revision: _` の無視は妥当。このフィールドを読むのは `StyleComparison::append_changed_seeds`
だけ（`grep` で確認）。出力にも、ほかの派生状態にも影響しない、無効化のためだけのカウンタである。
新しく開いた Workbook は常に 0 なので、rebuild を経た live 側と一致させることはできない。
比較は registries（`lreg`/`freg`）を引き続き厳密に見ている。キャッシュ本体（`by_index`, `classes`,
`different_pairs`, components, parents）は Journal 側にあり、Workbook の state_diff からはそもそも見えない。
キャッシュの正しさを機械的に保証するのは、warm と cold の答えの比較になる（m1 参照）。

## 無効化の経路
- `rebuild_with_empty`: 毎回 revision を上げる。`rebuild_keeping` もこれを経由するので、registry を
  保持しても revision は上がる（保守的）。registry を保持した rebuild では styles.xml は変わらないので、
  revision が上がらなくても答えは正しいはず。上げているのは安全側の過剰無効化。
- C6 の Rebase: `rebuild_derived` は `Loaded::load` を直接呼ぶ。そのため revision は**上がらず**、registry は
  R4 後の `refresh_styles_registry` のものが残る。同じ件数での番号の付け替えでは growth mark も変わらない。
  このとき stale を防ぐのは `save()` 終了時の `reset()` だけである（下のプローブ）。
- R4 と C7 の後の registry refresh: 同じ `save()` の中なので、終了時の reset がかかる。R3 の `calc_inputs`
  は save 冒頭の 1 回だけで、R4 より前に読む。
- 失敗した保存: `recover` が `replay` する（reset がかかる）。そのうえで終了時の reset もかかる。
- truncate: fast path は表を伸ばした op を切らない（`grew_styles` は replay に回る）。cell の `s` を戻すだけで
  styles.xml は変わらない。replay すれば reset がかかる。
- set_style と dxf の追加: 追記だけなので growth mark が変わる。既存 index の内容をその場で書き換える経路は
  `registry/styles.rs` に無い（`set_attr` は compaction の中と、新しい node の構築にしか無い）。
  `set_named_style` は `cellStyles` を追加しない。`cellStyleXfs` と `cellStyles` は mark に入っていないが、
  セッション中にこれらへ書く経路は無い。
- fork と復元: `self.shadow =` は replay と save の 2 か所だけ。

## Findings

### m1（Minor）: Rebase 保存の終了時 reset を守るのが white-box の assertion だけ
- 根拠: プローブ（コミットしない）。Base の styles に、正規形と空白だけが違う font を 2 つ置く
  （"Probe" と "Other"。Tree では等しく、バイトでは違う）。xf1 と xf2 がそれぞれを参照し、
  A1 s=2、D1 s=1、E1 s=1、B1=`CELL("color",E1)` とする。
  セッション 1（Rebase）で D1←Font(Probe)、A1←Font(Other) を書く。正規形の font と xf が P=3、Q=4 として
  追記されるが、それぞれ xf1、xf2 と解決上は等しいので、style seed は出ない。キャッシュは
  `{1,3}→c0, {2,4}→c1` になる。
  保存すると R4 が文書順に番号を付け替える（Q=3、P=4）。件数は同じなので、mark は
  `[0,5,2,1,5,0,0]` のまま、revision も 0→0 のままである。
  セッション 2 で E1←StyleIndex(3) を書く。cold の答えは seed あり。`commit.rs` の終了時
  `self.style_comparison.reset()` を消した変異では warm の答えが seed なしになる。そのため R3 が走らず、
  出力は `<c r="B1"><f>CELL("color",E1)</f><v>0</v></c>` で、`fullCalcOnLoad` も付かない（正しい出力は
  `<v>` を落として `fullCalcOnLoad="1"` を付ける）。
  この変異で落ちるのは `style_comparison_reset_covers_same_count_r4_remap` と
  `..._retains_chart_prefixes_and_resets_after_r4` の `by_index.is_empty()` だけである。新しいテスト
  `style_comparison_matches_cold_answers_across_kept_registries_and_rebase_save` は通ってしまう。
  セッション 1 で使われる xf が、どれも Base の xf と解決上異なるためである。
  変異を戻した実コードでは、プローブは通る（warm と cold が一致し、出力もバイト単位で同一）。
- 修正案: 上のプローブを、cold の参照 Journal と比べるテストとして入れる（Tree では等しくバイトでは違う
  Base の font 2 つ、Rebase 保存、付け替え後に StyleIndex で書く）。終了時 reset の変異が、出力のバイトで落ちることを確かめる。

### 変異の確認
- revision の bump を外す変異: `style_comparison_refreshes_after_registry_growth_and_sheet_rebuild`
  （drops=true、state.rs:853 の `!cached`、seed 単位で判定）と、新しいテストの white-box 部分（:999）で落ちる。
  seed 単位で落ちるテストがあるので、エンドツーエンドのテストを追加する必要はない。
- 終了時 reset を外す変異: m1 のとおり。落ちるのは white-box の assertion だけ。

### 性能
作者自身のベンチマーク（AB/BA ではなく 3 回）による。cold の `calc_inputs` は 0.085 ms 対 0.45 ms。
記録としてだけ扱う。

## 実行したもの
- `cargo test -p ooxml-xlsx --all-features --lib -- journal workbook::state_diff`（オラクル 12 と 13 を既定の件数で含む）: 739 passed, 0 failed, 33 ignored（472 s）。
- CI: レビュー時点で `test, clippy, codegen --check (Rust 1.99)` は pending（キュー待ち）。ほかの 8 ジョブは pass。マージ前に main ジョブの緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
