# PR #264 レビュー（Opus, round 1）

対象: core/xlsx-ej-c3c @ c49a1fb5619d3d8a86fa5b8de396b7528f704309

## 結論（先に）
既定ポリシー（`StripDependentCaches`）と `KeepStaleCaches` の出力は main と完全に同じだった（fixture 57 冊 × 全シート × 10 操作 = 1,720 ケースのハッシュが一致）。
レコードは `plan_strip` の `cells` をそのまま記録しているので、`StripDependentCaches` が strip するセルと構造的に一致する。
ただし `finish_calc_with` は、キャッシュ付きで書かれたセルを後の構造操作が strip した場合に、そのキャッシュを残してしまう（逐次実行なら strip される。M1）。
また、PR は main と衝突していて CI が一度も走っていない（M2）。converged: no。

## 前ラウンドの解消状況
（round 1 なので無し）

## Findings

### M1（Major）: 構造レコードに順序が無く、キャッシュ付きで書いた後に構造操作が来ると `finish_calc_with` が strip しない
- 根拠: `calc_strip_deps`（edit.rs）は `cached` のセルを除外集合に入れる。除外を外す `strip_later` は、seq 付きの seed と style seed からしか計算しない。`structural` のセルには seq が無いので、キャッシュ付きで書いた後に構造操作がそのセルを strip しても、除外されたまま残る。
  プローブ（`structural_calc_tests.rs` の `cached_book` を使用。コミットはしていない）の手順:
  1. `C1 = A1+1` をキャッシュ付きで書く（seq 1。挿入後の座標では C2）。
  2. `insert_rows(0, 1)` を実行し、記録された strips を C2 に写す。
  3. `CalcInputs::new(&[(0,C2)], &[], &[(0,C2,1)], &[(0,C2)]).with_structural(&post, …)` で `finish_calc_with` と `would_strip` を呼ぶ。
  結果は逐次 C2=`Empty`（strip 済み）、`finish_calc_with` 後の C2=`Number(2.0)`、`would_strip`=false。
  逆の順序（構造操作の後にキャッシュ付きで書く）では、逐次実行がキャッシュを残すので、無条件に strip するわけにもいかない（R3 の「nothing subtracted」をそのまま適用すると、今度はこちらがずれる）。
  つまり、C3c が提供する API では J2b が正しい入力を表せない。PR の「Deferred + finish_calc_with == sequential」テストは `cached` が空のときしか確かめていない。
- 修正案: `structural` に seq を持たせる（例: `&[(usize, CellIndex, u64)]`）。構造 strip の seq より前の seq を持つ `cached` セルを `strip_later` に加え、`would_strip`、`pending_strips`、`finish_calc_with` で共有する。両方の順序を固定ケースにし、「seq を無視する」変異で落ちることを確かめる。ADR-0024 の C3c note にもこの規則を書く。

### M2（Major）: main と衝突していて CI が一度も走っていない
- 根拠: `gh pr view 264` は `mergeable: CONFLICTING`、`gh pr checks 264` は「no checks reported」。衝突しているのは `edit.rs`、`sheet_ops/mod.rs`、ADR-0024。
  main 側では #228 が `add_sheet_with_id` と `add_chart_sheet` を `add_sheet_part` にまとめ、その中で `invalidate` を呼んでいる。
  作者はフルテストを 2 回に分けて回しており、完了の定義（CI 全緑）が確認できていない。
- 修正案: Codex が main を取り込む。そのとき `structural_calc = None` と `record_structural` を `add_sheet_part` に移す（`add_chart_sheet` も記録の対象になる）。ADR の note の操作一覧に `add_chart_sheet` を加えるか、対象外ならそう書く。さらに、`Invalidated` を捨てる呼び出しが黙って残らないよう、`#[must_use]` を付けるか、明示的な `let _` にする。

### m1（Minor）: `Deferred` では、strip で消える `t="s"` による共有文字列の読み込み失敗が拒否にならない
- 根拠: `edit_grid` で `shared_strings_active()?` が呼ばれるのは `delta = -(deleted_strings + strip.shared_refs)` が 0 でないときだけ。`Deferred` では `strip` が `Default` なので、strip 対象に `t="s"` のキャッシュを持つ数式セルがあり、sst が壊れている本では、逐次実行は拒否するのに `Deferred` は通る。`invalidate` 経由の `stage_shared_string_count`（`removed_shared_refs`）も同じ。異常な入力に限られるので Minor にした。
- 修正案: `plans_structural_strip()` のときは `planned.shared_refs` を見て `shared_strings_active()` を検証だけ行う。または、この差を ADR の note に既知の差として書く。

### m2（Minor）: 行・列操作のテストがシート 0 にしか当たっていない
- 根拠: `OPS` の行・列操作はどれも `worksheet_by_index(0)` に対して行う。別シートを編集したときに参照元シートのセルが記録されるか（3-D 参照・defined name 経由）は、fixture に頼っている。`cached_book` は 1 方向しか見ていない。
- 修正案: sweep に `s = 1` の行・列操作を加える。

### n1（nit）: `take_structural_calc` は上書きの意味論（最後の 1 件だけ）
- `edit_grid`、`delete` などは入口で `None` にするので、取らないまま 2 つの操作を続けると前の記録は失われる。note の (a) に書いてあるので問題は無い。J2b では「構造操作ごとに必ず取る」ことを呼び出し側の不変条件として書いておくとよい。

## 確認したこと（指摘なし）
- 既定ポリシーの不変性: ローカルの sweep（`reference/fixtures/xlsx` の 57 冊、Strip と KeepStale、10 操作、各シート）で、merge-base と PR の出力ハッシュが 1,720 件すべて一致した。異なるハッシュは 814 通りあり、成功したケースも多く含まれていた。
- レコードと逐次 strip の一致: `record_strips = planned.cells`（edit_grid）と `strip.cells` から削除シートを除いたもの（invalidate）は、`StripDependentCaches` が適用するのと同じ plan。座標は編集前（`grid.renumber` より前に plan を立てている）。
- `needs_full_calc` は逐次の条件と同じ: edit_grid では `!deps.formulas.is_empty()`、invalidate では `live` が空でないこと。`removes_calc_chain` は grid では `chain`、`delete_sheet` では true、その他のシート操作では false で、逐次実行とも一致する。
- `Err` と no-op は記録を残さない（入口で `None` にし、成功してから記録する）。
- `with_structural`、`structural_deps` を `would_strip` と `plan_calc_strips` が共有している（M1 の除外の問題も両方に同じように出る）。
- `cargo test -p ooxml-xlsx --lib structural_calc`（7 件）が通る。`cargo clippy -p ooxml-xlsx --all-targets --all-features -D warnings` も clean。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）
