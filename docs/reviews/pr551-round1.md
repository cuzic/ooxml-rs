# PR #551 レビュー（Opus, round 1）

対象: perf/xlsx-chartsheet-rebuild @ 83cfb710b0fd15081772f430048311089fc986a7

## 結論（先に）
`add_chart_sheet` が `rebuild()` をまたいで registries を残す変更。名前・位置・遅延活性化・拒否の経路は正しいが、
既定の `CalcPolicy::StripDependentCaches` で chart sheet の追加が 3D 参照の依存セルのキャッシュを剥がすと
（`invalidate` → `strip_cells`）、`t="s"` の数が減るのに残した文字列 registry の `refs` は減らない。
以後の文字列書き込みで `sst/@count` が fresh scan と食い違う（main では一致）。converged: no（Major 1）。

## 前ラウンドの解消状況
初回。

## Findings

### M1（Major）: chart sheet の追加でキャッシュが剥がされると、残した文字列 registry の `refs` が fresh scan と食い違う
- 根拠: `add_sheet_part`（`sheet_ops/mod.rs`）は `invalidate` を chart sheet にも通す。`three_d_and_sheet_callers()` の依存は
  位置に関係なくすべての 3D 式で、policy が `StripDependentCaches`（既定）なら `strip_cells` が `t="s"` を消し、
  `change.removed_shared_refs` に数える。chart の経路は `change.stage(..)?` の戻り値を捨てて `apply_registry_edit` に入り、
  `wb.registries = registries` で剥がす前の `refs` を戻す。PR の前提「A chart sheet adds no worksheet, string or style」は
  正しいが、「registry が数えているセルを変えない」は成り立たない。
  プローブ（リポジトリ外で作った 3 シートの base。Sheet1: `A1 t="s"`、`B1 t="s"` の `<f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v>`、
  sst `count="2"`。手順: `C1 = "a"`（活性化、count 3）→ `add_chart_sheet("Plot", .., pos)` → `D1 = "new"` → `to_bytes`。
  比較: 追加後の bytes を開き直して `D1 = "new"`）:
  - PR head、pos 0/1/2/3 すべて: sequential `sst count="4" uniqueCount="3"`、reopen `count="3" uniqueCount="3"`、bytes 不一致。
  - `sheet_ops/mod.rs` だけ main に戻す: 両方 `count="3"`、bytes 一致（回帰）。
  実際の `t="s"` は A1・C1・D1 の 3 つなので、PR head の `count="4"` が誤り。Journal は shadow を `Deferred` で回し
  （`journal/replay.rs:38`）add の時点では剥がさないので、PR のテスト（Journal と oracle base、`t="s"` の式キャッシュなし）では出ない。
  `add_chart_sheet_keeps_the_registries_equal_to_a_scan` は fresh `SharedStrings::activate` と本当に比べているが、
  剥がしの入力が無い。
- 修正案: chart の経路で `removed_shared_refs` を残し、戻した `registries.strings.refs` から引く（または
  `removed_shared_refs != 0` のときは文字列 registry を戻さない）。既定 policy・`t="s"` 式キャッシュ・3D 参照の
  base で「add 後の文字列書き込みの bytes = 開き直して同じ書き込み」を確かめるテストと、lookup_dump の比較を足す。

### m1（Minor, 既存）: シート追加での剥がしが `sst/@count` を下げない
- 根拠: 上のプローブで add 直後の bytes は `count="3"` だが、`t="s"` は A1・C1 の 2 つ。`add_sheet_part` は（worksheet・chart とも）
  `stage_shared_string_count` を呼ばない（`commit` は呼ぶ）。main でも同じ。この PR の回帰ではない。
- 修正案: follow-up。M1 を直すときに同じ `removed_shared_refs` で count も段取りするとよい。

### m2（Minor）: PR タイトルが実装を誤って説明している
- 根拠: タイトルは「add_chart_sheet without a whole-workbook rebuild」だが、`rebuild()` は今も呼ぶ（本文と ADR note は正しい）。
- 修正案: 「add_chart_sheet keeps the registries across its rebuild」などにする。ADR note (b) の「the registries are not
  position-keyed … are exactly what a fresh activation … would give」は M1 の条件（剥がしが無いとき）を書き足す。

## 確認して問題なかったこと
- 拒否: 名前の重複・位置の範囲外は `apply_registry_edit` の前に返り、bytes も registries も変わらない
  （`a_refused_chart_sheet_leaves_the_bytes_unchanged`）。`rebuild()` の失敗は poison なので registries の喪失は見えない。
- 遅延活性化: 未活性なら `take` は `None/None` を戻し、main と同じ（次の書き込みで scan）。
- 位置: `SharedStrings`（part・prefix・entries・reuse・refs）も `Styles` もシート位置を持たない。`census_sheet_parts` は
  chart sheet を数えない。生成する chart/drawing/chartsheet の XML に `numFmtId`/`dxfId` は無く、`scan_ids` の結果も変わらない。
- `max_ref` が書き込みで上がらないのは add 無しの sequential でも同じで、この PR で新しく生じた差ではない。
- 未解決の問い（worksheet の追加などほかの構造操作も `rebuild()` で registries を落とす）: 記録のみ。直さない。
- 干渉: PR #276 も `sheet_ops/mod.rs` に触る。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
