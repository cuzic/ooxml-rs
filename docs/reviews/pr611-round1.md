# PR #611 レビュー（Opus, round 1）

対象: perf/xlsx-save-serialize-once @ c5d0213f150e3b8cd6bf2a62c85bd84229de6e00

## 結論（先に）
実装の挙動は正しいと判断した。refresh を rebase の後ろへ動かしても、serialize の前に refresh 済みの registry を読む箇所は無い。出力バイト、保持される registry、`base_style_counts` が読む値は main と同じになる。
ただし、この PR の中心の不変条件「編集したシートの `numFmtId`/`dxfId` は、出力テキストから読み直す」を守るテストが無い。手書きの変異はスイートの全テストを生き残った（M1）。
converged: no（Major 1）。M1 はテストを 1 本足せば閉じる。

## 前ラウンドの解消状況
round 1 なので無し。

## 確かめたこと（指摘なし）
- **出力・registry が main と同じ（重点 1）**: 次の各処理が `registries.styles` を読まないことを grep で確かめた。
  - `to_bytes_rebasable_against`（`rebase.rs`、`&self`、package だけを読む）
  - `rebase_after_save` / `rebuild_derived`（`Loaded::load`、`load_context`。registries はそのまま残す）
  - C5 `grow_dimension`、C7 `canonicalize_cells` / `canonicalize_rows_cols`（`canonical.rs`。registry を activate しない）
  - `sst_counts_after_compaction`（strings だけ）

  したがって、refresh 前の stale な registry が serialize や rebuild に漏れる経路は無い。`defer` を C5/C7 より前に `registries.styles.is_some()` で決めているが、C5/C7 は registry を作らないので、main の「refresh の時点で Some か」と同じになる。
  `output_memo` から serialize までの間に走るのは、`KeepScanMemoOnError`、`save_fault_point(Canonical)`、`PublishEarly`（いずれもテスト専用）だけ。
- **失敗経路（重点 2）**: `try_rebase` が `None` を返す 3 経路は、どれも reopen に落ちる。reopen の `base_style_counts` は同じテキストを全部走査するので、refresh のエラーはそのまま保存のエラーになる。`Err` のときは `recover` が replay する。
  - `rebase_after_save` の Err
  - 遅らせた refresh の Err
  - `base_style_counts` の Err

  既存の次の 2 つは手元で通った。
  - `a_failed_or_panicking_save_changes_nothing_under_rebase_too`
  - `a_failed_rebase_is_a_reopen`

  エラーの種類が変わりうるのは、refresh と serialize が両方失敗する保存だけ（PR 本文に記載あり）。refresh は「pre-compact の activation が通れば失敗しない」契約なので、実害は無い。
  fallback の reopen で memo を捨てる差は性能だけで、ADR note に書いてある。
- **旧順序に残す条件（重点 4）**: `defer = refresh && Rebase && !NoReopen (&& SERIALIZE_ONCE)`。plan が無いときと `sst_after` が無いときは serialize の直後に旧 refresh を走らせ、`try_rebase` の冒頭の 2 つの早期 return と一致する。漏れは無い。
- **ids の無い entry が `style_scan` に漏れないか**: 漏れない。`scan_parts` は ids の無い entry を `kept` から外して読み直すので、保持される memo の entry は必ず `ids: Some`。
- **Instant/SystemTime（重点 5）**: diff に無い。`tick()` は `cfg(test)` でだけ `Instant::now` を使う既存のもの。
- **手書き変異（重点 3）**:

  | 変異 | 結果 |
  | --- | --- |
  | B: `scan_parts` が dirty な木でも `source()` を読む | killed（`style_scan` の 4 本が `VERIFY_SCAN_MEMO` で落ちる） |
  | E: `output_memo` の `!original_lost` を外す | killed。ただし落ちたのは `journal::tests::fast::oracle14_generators_take_the_fast_path_often_enough`（乱数生成）の 1 本だけ。下の m2 を参照 |
  | A: `output_memo` が編集済み census シートに Base の `ids` を残す（`PartScan { ids: e.ids, max_s: Some(max_s) }`） | **生き残った**: `journal::` の lib テスト 803 本がすべて通過。M1 を参照 |
- 手元（`CARGO_TARGET_DIR` は専用）:
  - `cargo test -p ooxml-xlsx --all-features`: lib 1205 passed、統合テストもすべて ok
  - `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings`: 警告なし
  - 長時間のオラクルは回していない（PR 本文の結果を読んだ）

## Findings

### M1（Major）: 編集シートの `numFmtId`/`dxfId` を出力テキストから読み直す経路を、どのテストも守っていない
- 根拠:
  - 変異 A では、遅らせた refresh が編集済みシートの ids を Base の memo のまま使う。`journal::` の全テスト（スイートの oracle を含む）が通る。
  - 既存のテストは、シート内の `dxfId`/`numFmtId` を増やす編集をしていない。scan テキスト `numFmtId="900"` は sst に入るので、シートの ids は変わらない。
  - 次の使い捨てプローブ（`style_scan.rs` に追加。コミットしていない）は、変異 A を `VERIFY_SCAN_MEMO` の assert で落とした。`max_ref` の `(Dxfs, 1)` が欠ける。未変異のコードでは通る。

    ```rust
    let mut j = Journal::open(base()).unwrap();
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();                       // memo あり
    put(&mut j, add_dxf(true));
    put(&mut j, add_dxf(false));
    put(&mut j, cf("A1:A3", greater_than(Some(1)), CfMode::Add)); // Sheet1 に dxfId="1"
    put(&mut j, on(0, 1, 0, CellCall::Number(3.0)));
    j.save().unwrap();                       // DEFERRED_REFRESHES が +1
    assert!(registry_is_a_whole_scan(&mut j));
    ```

  - 回帰したときの影響: 保持される registry の dxf の参照最大値が古くなり、次の保存の compaction が誤る。
  - この PR が消した 2 回目の serialize は、まさにこの ids を読むためのものだった。だから、ここを守るテストは必須と判断した。
- 修正案: 上のプローブを `style_scan.rs` にテストとして入れる。変異 A を `SaveMutant` か `mutant_hooks` の hook にして、verify off の白箱比較で killed を確かめる（`RefreshTakesBaseMemo` と同じ形）。

### m1（Minor）: `scan_parts` が clean な木を `source()` から読むようになり、`max_part_bytes` を確かめなくなった
- 根拠:
  - core の `read_current` は、clean な木について `read_original_with_limit` で上限を確かめていた。新しい読み方は、どの activation でも（遅らせた refresh に限らず）上限を見ない。
  - Rebase の後、描き直した木の source は出力テキストなので、上限を超えうる。main では memo なしの次の activation が Err になり、この PR では Ok になる。
  - 既定の上限は 1 GiB。安全側の Err → Ok で、出力は同じ。
  - あわせて、`VERIFY_SCAN_MEMO` の全走査も同じ読み方を通るので、「clean な木の source が archive のバイトと同じ」をもう独立に確かめていない（`VERIFY_SERIALIZE_ONCE` は描き直したパートだけを見る）。
- 修正案: ADR note に挙動の差を 1 行書く。テストでは `scan_parts` に `cfg(test)` の確認を足す。「clean な木の `source().as_bytes() == read_part(name)`」を、verify が on のときだけ見る。

### m2（Minor）: `output_memo` の `!original_lost` を守るテストが無い
- 根拠: 変異 E を落としたのは、乱数生成の `oracle14_generators_take_the_fast_path_often_enough` の 1 本だけ。seed やケース数が変われば生き残りうる。`the_scan_memo_is_not_taken_for_a_detached_part` は `scan_parts` 側だけを見ている。
- 修正案: 遅らせた経路の detached のテストを足す。
  - 例: Base の最大 `s` を持つセルを `StyleIndex(0)` で下げる。
  - 同じシートに `AddTable` をかけて、シートの part を detached にする。
  - Rebase で保存して、`registry_is_a_whole_scan` を確かめる。

  または、`output_memo` を detached の workbook に直接呼ぶ単体テストでもよい。

## Open question への推奨
Reopen の refresh を無くす件は、**別 PR を推奨する（優先度は低い）**。
- Reopen は既定ではなく、Rebase の fallback と明示的な指定のときだけ使う。
- やるなら、reopen した shadow（original = 出力）に `output_memo` を渡して `activate_with` を呼ぶのが素直。この PR の仕組みがそのまま使える。
- 変わるのは次の 2 点。どちらも Err ⇒ byte-identical のテストと、ADR note への記録で足りる。
  - エラーの位置: serialize の前から、reopen の後へ
  - 部品サイズ上限の確認: inflate に一本化される

## 他の open PR との干渉
`journal/commit.rs`、`registry/styles.rs`、ADR-0024 に触れる open PR は、#611 のほかに無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
