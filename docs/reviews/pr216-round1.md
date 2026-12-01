# PR #216 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1e @ 583cb56deac97ca6748249ba1f609af87c330e00

## 結論（先に）
oracle 11（history independence）は ADR の定義にほぼ忠実で、F と L の差はノイズだけ、比較は zip 全体のバイト一致 + P + oracle 4。
ノイズ生成器を手で壊す変異（書き戻しを落とす、Base の index でなく 0 に戻す）はどちらも 256 ケースで即座に落ちる。
一方、oracle 4（Base に対する局所性）は §9.1 よりかなり緩く、決定的な（履歴に依らない）局所性違反をほぼ素通しする。
oracle 11 は F と L を比べるので決定的な違反は捕まえられず、この緩さは J1 の受け入れを偽って通しうる。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと（問題なし）
- F と L の差: `drive(.., with_noise=false)` は `It::N`（variant 2 の `pre` を含む）と `It::Rt` を飛ばす。F の op 列と拒否結果は一致を検査している。
- 比較: variant 1–3 は `fo.bytes != lo.bytes`（zip 全体）、P、F と L 両方の oracle 4。variant 4 は P のみ（ADR どおり）。oracle 1 の述語は未接続（下の m3）。
- ノイズ: 4 種のブロック（値変更 7 種 + 書き戻し、6 種のパッチ + Base index の書き戻し、Base 値、Base index）。
  対象は Base 内容を持つ R2 可能セル（`table`）、variant 2 は F の最初の op より前、variant 3 は F の内容 op 直後のスタイル往復
  （`s` の無いセルでは `set_style_index(0)`）。variants 1–3 はノイズ拒否を失敗扱い（strict）。
- 実際に効いているノイズ（決定的 256 ケース、受理された op を数えるよう手で計測）:
  variant 1: 74 ケース / 241 op（ノイズ 0 は 16 ケース）、variant 2: 81 / 477（3）、variant 3: 69 / 234（13）、variant 4: 32 / 140（5）。round trip 109。
- ノイズ生成器の手書き変異: (a) 値変更ブロックの書き戻しを削除 → `history_independence` が P 差で失敗。
  (b) スタイル書き戻しを常に `StyleIndex(0)` → P 差で失敗。
- 4 つの変異テスト（NoR2, NoR4, NoC7, DimensionByTracked）と `locality_rejects_a_stray_change` は通過（=各変異を殺す）。journal テスト 106 件 green。

## Findings

### M1（Major）: oracle 4 が §9.1 より大幅に緩く、決定的な局所性違反を通す
- 根拠: `allowed.rs` の `locality` に、`D3` だけ書いた正しい出力を手で改竄したものを渡した（changed = `["D3"]`）。すべて `Ok(())`:
  1. `Sheet1!A5` の式を `<f>1+1</f><v>2</v>` → `<f>1+5</f><v>6</v>` に書き換え（何にも依存しない式セルのテキスト変更。strip ですらない）。
  2. `Sheet1!A1` の値 `1` → `99`（数値セル。`Sheet2!A1` が式なので A1 という A1 参照が全シートで許可される: `strip_candidates` と `cells` がシートを区別しない）。
  3. `Sheet2` に `D3` を新規作成（`D3` が Sheet1 の changed なので全シートの `D3` が許可される）。
  4. op の無い行の属性変更（`<row r="5" ht="40" customHeight="1">`、`<row r="6" s="2" customFormat="1"/>` → `<row r="6"/>`）: `sheetData/row` が `Kind::Container` で全行の開始タグを切っている。
  5. `dimension` を `A1:Z99` に（`EditAttrs(["ref"])` が値を問わない。これは oracle 1 側の述語で見る想定なら nit）。
  いずれも履歴に依らない（F と L で同じ）ので oracle 11 のバイト比較でも捕まらない。たとえば「R3 が依存の無い式セルのキャッシュまで剥がす」
  「保存時に全式セルを再レンダリングする」実装は oracle 4 と 11 を両方通る。
- 修正案: (i) `cells` を (シート, A1) で持ち、シートごとに許可する（p4 に per-part の cells を渡す）。
  (ii) changed set 以外の式・`ref` セルは「`<v>` と `t` の除去（キャッシュ strip）だけ」を許す行にする（`f` 要素とその他の属性は不変）。
  できれば strip 集合をテスト側で依存から計算して（推移閉包、oracle 1 の strip 述語と共有）その集合に絞る。
  (iii) 行は changed set のセルを含む行（と新規作成行）だけ Container を許す。
  (iv) 改竄プローブ 1–4 をそれぞれ `locality(..).is_err()` の固定ケースにする。

### m1（Minor）: oracle 4 の changed set が Journal 自身の `tracked_differs` から取られている（循環）
- 根拠: `history.rs` `drive` の `changed`。`differs` を余計に立てる不具合は oracle 4 の許可集合を広げる。現状は L 側のその種の不具合は F とのバイト比較で捕まるが、F 自身（ノイズ無し）の過大な changed set は捕まらない。
- 修正案: 許可集合をログの op が名指したセル（テスト側で計算）で上から抑え、`changed ⊆ 名指しセル` も assert する。

### m2（Minor）: variant 2 の「F の各 full content op の前に別の値」が `write_cells` に掛からず、`Single` でも 50% の確率
- 根拠: `plan` の `FOp::Write` 分岐は `pre` を入れない。`pre: bool` はランダム。ADR は "before each of F's full content ops"。
  `write_cells` は §7.1 のバッチ経路で別コードなので、その前置書き込みの履歴独立は検査されていない。`ClearValue` を full content に入れない判断も ADR に照らして明記したい。
- 修正案: `Write` の各セルにも（除外セル以外）前置書き込みを入れる。`pre` は残してよいが `Write` 側も同じ扱いに。

### m3（Minor）: oracle 1 の述語を oracle 11 で検査していない、fixture が oracle 1 より少ない
- 根拠: ADR oracle 11 は "equal P, oracle 1's predicates and oracle 4's locality" と "Over the dimensions of oracle 1's fixtures"。
  PR は述語を J1b に回している（Open questions に記載あり）。fixture は `OutOfOrder`（oracle 1 にある）を含まない。Group の `table` に Base の平文セル `B6` が無い。
- 修正案: J1b 合流時に述語を `run_plan` に接続し、`out_of_order_dependent_workbook` と `B6` を加える。follow-up でよい。

### n1（nit）: `allowed.rs` の `#[allow(clippy::all, unused_imports, …)]`
- AGENTS.md は `#[expect]` を推奨。`#[path]` 共有で発火が不定なら `allow` のままでよいが、理由文にその旨を。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
