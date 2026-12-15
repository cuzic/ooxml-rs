# PR #302 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j3d @ 8f152f0853e0763b83c9f6e949dc50189b912766（53eb37a2 以降の差分。main の取り込み 071676e9 と 5bed7bf2 は `--remerge-diff` が空で、手書きの衝突解消は無い）

## 結論（先に）

converged: **yes**。M1、M2、M3 は直っており、owner 決定（style 表を増やした op の cut は replay）は挙動で確かめた。
自作の乱数比較 35,000 件で fast と replay の差は 0。残りは Minor 2 件と nit 3 件で、マージを止めない。

## 前ラウンドの解消状況

- M1: 解消。新しい snapshot から戻す。順序を元に戻すと `m1_two_cells_in_one_empty_container_leave_nothing_dirty`、`oracle14_kills_the_m1_and_m2_mutants`、`truncate_fast_equals_replay_on_a_ragged_base`、`random_cuts_agree_with_replay_short` が落ちる。
- M2: 解消。`saw_row` の条件を消すと `m2_a_row_a_snapshot_saw_stays`、`a_session_row_goes_with_the_snapshot_that_saw_none`、`oracle14_kills_the_m1_and_m2_mutants` が落ちる。
  このほか、乱数で引く oracle 14 の 256 件版 3 本は M2 の差し戻しでは落ちなかった。固定 seed の 1,500 draw のテストが検出を担保している。
- M3: 解消。cut 直後の保存は別の Journal（`a2` / `b2`）で行い、追加の op は未保存の `a` / `b` で続ける。dirty フラグと行 index 全体も比べる。
- m1: 解消。skip は `ArrayResultCell` と `TableRange` の両方を含む panic だけで、ほかは `resume_unwind`。上限は 400 draw で 4 件、実測 0 件（上限は coverage テストだけにあり、proptest 側には無い）。
- m2、m3: owner 決定で解消。`fast_plan` の判定を消すと 8 本落ちる（`a_cut_that_created_an_xf_replays_and_its_index_is_refused_alike`、`rolling_back_a_new_fill_three_hundred_times_behaves_as_after_replay`、oracle 14 の 2 本など）。

## Findings

### m1（Minor）: 構造 op の直後の値の書き込みが、style registry の再走査で遅くなった
- 根拠: 構造 op は registry を捨てる。`accept_inner` は style を触らない op でも `style_growth_mark()` を呼び、`Styles::activate` が全シートを走査する。
  10,000 行のシートで「行の挿入 → `set_number`」を 9 回（release、中央値、負荷平均 約 8）。`set_number` は mark ありで 101 ms、`accept_inner` の mark 2 回を外すと 5.5 ms。構造 op 自体は 159 ms と 156 ms。
  replay も同じ経路なので、挿入と書き込みが交互のログでは replay も遅くなるはず（replay は計測していない）。その次の `set_number` は 0.1 ms 以下。
- 修正案: registry が未活性なら活性化せず「無し」と記録する。前後とも未活性なら増えていない。前が未活性で後が活性なら増えたとみなすか、style を書く op だけ先に活性化する。

### m2（Minor）: 「`cellXfs` だけを見る mark は等価な変異」は誤り（本体の挙動は正しい）
- 根拠: `fills` 表の無い styles（`cellXfs` に `fillId="0" applyFill="1"` の xf がある）で `set_fill(NoFill)`。`ensure_reserved` が予約の fill 2 件を足し、xf は既存のものに当たる。
  表の数は fills 0 → 2、cellXfs 4 → 4。本体は `grew_styles = true` で replay し、fills は 0 に戻る。`OnlyCellXfsMark` では fast になり、fills が 2 のまま残る。
- 修正案: この例を `the_growth_mark_mutants_are_killed` に足して変異を殺し、ADR note (g) と PR 本文の「equivalent」を直す。

### n1（nit）: ADR note (g) とコードのコメントは「replay が `grew_styles` を計算し直す」と書くが、replay は `accept` の `fast` を捨て、log には append 時の値が残る。同じ op 列なら値は同じなので実害は見つけていない。
### n2（nit）: 再適用後の mark の検査（`fast_exec` の「a kept op grew a style table」）を消しても `journal::tests::fast` と `snapshot` のテストは全部通る。残す op の項目は表に残っているので、到達する入力も見つけなかった。防御の検査だとコメントに書けばよい。
### n3（nit）: PR 本文の Open question 2 の後半（「出力は等しい」「行 index は空行を除いて比べる」）と 4（20%）が古い。

## 確かめたこと

- **順序と混在**: 新しいセル、既存の行、自己閉じの行、構造 op で空になった行、2 セル書き込み、merge、途中の save と truncate を混ぜた。手書きの 6 通り（A8、B8 の書き込みと消去の順を変えたもの）と乱数比較で差 0。
- **M2 の規則と PR #156 M1**: snapshot を古い順に戻すと session row が残る。単体テストの期待値も変わった。ただし R2 はこの経路を通らない。`ClearValue` は `<c r="A8"/>` を残すので、snapshot で無かったセルは「戻った」にならず、
  `write_back` の `restore` は両側にセルがあるときだけ呼ばれる。`None` の snapshot を戻すのは `fast_exec` だけで、そこは新しい順。
- **growth の記録**: 失敗した append（Target の注入）、拒否された append、save、truncate の後に、(1) 値だけの cut は fast、(2) 新しい xf を作る op の `grew_styles` は true、(3) `StyleIndex(3..7)` の受理・拒否、表の数、保存バイトが fast と replay で等しい。
  panic した append は、自作のプローブで panic が起きず（注入点を通らなかった）、確かめられていない。PR の `a_stale_shadow_after_a_panicked_call_is_settled_then_cut_fast` は値だけの op を見る。コード上は、次の呼び出しの replay が registry を作り直す。
  拒否された op は、plan が表の写し（`p.next`）に書くので registry に残らない。barrier と 2 セル以上の `write_cells` は `eligible` が false のまま。
- **dxfs、cellStyles、cellStyleXfs、行・列の style**: dxfs は barrier だけ、行・列の style は対象外の op だけが増やす。cellStyles と cellStyleXfs を増やす Journal の op は見つけなかった。
- **sst**: 増加を観測できる op は見つけなかった。error.rs に sst の件数の上限は無い。sst part の無い Base で 3 通り（全部 cut、一部 cut、cut 後に別の文字列とシート追加）とも保存バイトが等しい。
- **1/6 から 1/8**: coverage テストは cut 295、fast 43。growth の判定だけで replay になった cut は 24 件で、足すと 67 件（22.7%）。前回は 307 件中 62 件（20.2%）。`fast_plan` の差分もこの条件だけ。ほかに適格性を失ったものは無い。
  styles part が無い・読めないファイルは Journal が開けないので、「mark が None なら replay」で fast を失う例は作れなかった。
- **J3b のテストの `fast_off`**: fast path 上の fault は `a_fault_in_each_step_falls_back_to_replay`、`a_panic_in_each_step_is_settled_by_the_next_call`、`a_poisoned_shadow_in_the_fast_path_falls_back` が見る。
  fast と fallback の replay の両方が失敗する組はテストに無い。プローブでは `Err(Internal)`、`Broken { at: 0 }`、`truncate(0)` で回復、保存は Base と同じで、正しい。固定テストに足す価値はある。

## 乱数比較（コミットしていない、release）

- 自作の生成器（3 列 × 8 行、2 シート、4 fixture、難しい op 0 / 8 / 20%、`StyleIndex` 0〜7、追加の op、save）: 15,000 件（cut 23,346、fast 10,034）と、`NamedStyle`、`NoFill`、罫線、`Duration` を足した 20,000 件（cut 31,287、fast 10,584）。**差 0、fallback 0**。2 回目は同じ seed から別の op を引く。
- PR の `random_cuts_agree_with_replay`: 10,000 件（cut 12,336、fast 6,359）で差 0。PR 本文の「12,701 cuts, 8,980 fast」は growth の判定より前の数字とみられる。
- `oracle14_2k`、`oracle14_structural_2k`、`oracle14_ragged_2k`: 通過。`journal::tests::fast` は ignored を含め（timing を除く）30 passed。
- 全 workspace のテスト、clippy、codegen は回していない。CI の該当ジョブ（test, clippy, codegen）は最後に見た時点で未完了、ほかの 8 ジョブは成功。

## 他の open PR との干渉

今回は確かめていない（main の取り込みに衝突は無かった）。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 3）。マージの前に CI の test ジョブが緑であることを確かめる。
