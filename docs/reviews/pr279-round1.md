# PR #279 レビュー（Opus, round 1）

対象: impl/xlsx-phase5e3-chart-refresh @ 53ce98c9f8e01714f52e00e2a435cab688c6448f

## 結論（先に）
`refresh_chart_caches` は §7.2 の拒否条件をすべて全体の `Err` にし、全チャートを検証・計算してから 1 つの `RegistryPlan` で反映する。
拒否時の全バイト一致、局所性（キャッシュ内の `ptCount`/`pt` だけ）、値の正しさ（欠損点・日付・1904・ST_Xstring・CR）を
プローブで確かめ、壊れたファイルや黙った誤りは見つからなかった。
残りは文書とエラー分類の Minor で、follow-up でよい。converged: yes。

## 前ラウンドの解消状況
初回ラウンド。PR #193 n1（`pub mod escape`）は `__xstring_decode` の再公開に変わった。外部の参照は無い。

## 確認したこと（プローブ、コミットしない）
- 引用符付きのシート名 `'R&D''s'!A2:A2`: 解決し、新しい値で更新する。セル文字列の `\r\n` は `&#13;` で書かれ、再読込で CR が残る。
- チャート直下の c14 `mc:AlternateContent`（style）と、`pt` ごとに改行した整形済みのキャッシュ: 値が同じなら `Ok(0)` で全バイト一致。
  値を変えると AC のバイトと `pt` 間の空白はそのまま残る。
- 真偽値・キャッシュの無い数式・`1e-20`・`-0`・`1e21`・空文字列: numCache は欠損点（0 にしない）、strCache は `TRUE`/空の点になり、§7.1 と一致する。
- 既定でない接頭辞 `x:` と `<x:numCache  />`（空白入りの自己終了）: 同じ接頭辞で展開し、XML として読める。
- `Sheet1!$A$1:$XFD$1048576`: `Err(InvalidChart)` で全バイト一致（m1）。`$A$1:$AZ$40000`（208 万セル）は 1.3 秒で `Ok`。
- 拒否するチャートと更新できるチャートが混在するときの全体不変、Err/panic/StalePlan の注入、ooxmlsdk での読込、
  キャッシュの外側の一致は、既存テスト（`unsupported_charts_refuse_the_entire_workbook`、`refresh_registry_faults`、
  `equals_insertion_in_both_date_systems_and_preserves_other_bytes`）で確かめられている。
- `reference/fixtures/xlsx/poi` で `corpus_sweep` を回した結果: succeeded=25 skipped=2 with_charts=1 changed_parts=0。
  PR 本文の 366 件の走査は手元にコーパスが無く、再現していない。
- ADR-0024: `Journal` は `pub(crate)` で、Journal の外からは逐次 API として呼ぶだけになる。干渉は無い。
- 他の PR: #277（template.rs の別の hunk）と #278（source.rs の `read_range`）は、どちらも `git merge-tree` で衝突しない。
  #278 は `read_range` に Journal の strip 判定を足すが、Journal の外では `chart_strip` が `None` なので、refresh の挙動は変わらない。
  ケース番号 52 の重複も無い。

## Findings

### m1（Minor）: 範囲が大きすぎる `c:f` は `ChartNotRefreshable` ではなく `InvalidChart` で拒否される
- 根拠: `read_range` の `try_reserve_exact` 失敗は `Error::InvalidChart`（source.rs）。refresh はこれを変換しない（refresh.rs L172）。
  `Sheet1!$A$1:$XFD$1048576` で `Err(InvalidChart)` になる。バイトは一致する。Python の分類は `InvalidInput` になり、
  ファイル内容による拒否の `Refused` と食い違う。テストも無い。
- 修正案: refresh では `InvalidChart` を `self.refuse(...)` に変換し、拒否テストの表に 1 行足す。

### m2（Minor）: 対象外の役割のキャッシュは古いまま `Ok` になる。ADR の注記に書かれていない
- 根拠: refresh.rs L149-157 は `ser` 直下の `val|cat|xVal|yVal|tx` だけを更新する。`c:bubbleSize`、`c:errBars` の `c:plus`/`c:minus`、
  セルに結んだタイトル（`c:title/c:tx/c:strRef`）や `c:dLbl/c:tx/c:strRef` は、`c:f` を解析する（定義名などなら拒否する）が、
  キャッシュは更新しない。プローブで `val` を `bubbleSize` に変えると、B2 を 77 にしても `Ok(0)` で古い値が残った。
  Issue #207 のスコープ通りだが、post-acceptance note は「キャッシュの無い参照・リテラル・chartEx は保持」としか書いておらず、
  呼び出し側は全キャッシュが新しくなったと読む。
- 修正案: note に「更新するのは系列の val/cat/xVal/yVal/tx だけ。bubbleSize・誤差範囲・タイトル・データラベルのキャッシュは残る」と書く
  （`bubbleSize` は系列データなので、対象に足すのが望ましい）。

### m3（Minor、owner 判断）: 数値書式付きセルを指す `strRef` のキャッシュが、Excel の表示文字列から生の数値に変わる
- 根拠: `str_point` は `Number` を `format_f64` で書く（source.rs）。Excel は strCache に書式後の表示文字列（`Jan-20`、`10%`）を
  書くので、日付や百分率が混じったカテゴリや系列名は、セルを編集していなくても `43831`、`0.1` に置き換わる。
  Excel は開くときに再計算するので Excel では見えないが、キャッシュを読む読み手には表示が変わる。§7.1 の共有規則で、
  Issue は規則の複製を禁じているので、この PR の欠陥ではない。
- 修正案: ADR-0017 の note に記録し、strCache に書式後の文字列を使うかを owner の判断として follow-up にする。

### m4（Minor、文書）: P5e-1 で作れる列全体・行全体の参照があると、ブック全体が更新できなくなる
- 根拠: `insert_chart` は `Sheet1!$A:$A` を受け付ける（`parse_ref` の `allow_whole = true`）。refresh は §7.2 に従ってこれを拒否する。
  そのため、自分で作ったグラフが 1 つあるだけで、ブックの全チャートが `ChartNotRefreshable` になる。ADR 通りだが、note に書かれていない。
- 修正案: P5e-3 の note に 1 文足す（「P5e-1 の列全体参照のグラフを含むブックは refresh を拒否する」）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 0）
