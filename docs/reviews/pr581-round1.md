# PR #581 レビュー（Opus, round 1）

対象: perf/xlsx-rename-sheet-scan @ 2c4bdb7fcdb4acc007d28dcb1a16974b39185093

## 結論（先に）
prefilter の保守性の議論に穴が 1 つある。「decoded value の run の文字は生テキスト上で連続した文字として現れる」という前提が、
**子要素で分断された要素テキスト**で崩れる。`RawNode::text()`（と registered formula の収集）は子要素をまたいでテキストを連結するので、
`<f>Q<x/>ux!A1</f>` は後段のパスにとって `Qux!A1` だが、生テキストに `qux` は無く part が quiet にされる。結果、main と出力が変わる
（main が書き換える数式を残す / main が拒否するものを `Ok` にする）。converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: 子要素で分断された数式テキストを持つ part が quiet になり、main と挙動が変わる（`Ok` での黙った誤り・拒否の消失）
- 根拠: 一時プローブ（コミットしない）で、`scan_prefilter_tests.rs` の `book`/`outcome` を使い、シート `Host`/`Data`/`Qux` の
  ブックで `rename_sheet("Qux", "Renamed")` を `Mode::Off`（= main の経路）と `Mode::On` で比べた:

  | 置き場所（Host シート） | Off（main） | On（本 PR） |
  | --- | --- | --- |
  | `<c r="A1"><f>Q<x/>ux!A1</f></c>` | `Ok`、1 件書き換え | `Ok`、0 件（`Qux!A1` が残る＝ぶら下がり） |
  | `<formula1>Q<x/>ux!A1</formula1>`（データ入力規則） | `Err`（UnrewritableReference） | `Ok` |
  | `<cfRule><formula>Q<x/>ux!A1</formula>`（条件付き書式） | `Err` | `Ok` |
  | グラフ `<c:f>Da<c:x/>ta!A1</c:f>`（rename `Data`） | `Err`（`c:f with child elements`、mod.rs の明示的な拒否） | `Ok`、0 件 |
  | `<definedName>Q<x/>ux!A1</definedName>` | `Ok` 1 件 | 同じ（`text_cannot_mention` は連結後のテキストに掛かるので正しい） |

  原因: `Needle::part_cannot_mention` は生バイトに run があるかだけを見る。閉世界スキャン自身は子要素の前後でテキストを
  区切るので（`flush` が Start/End で走る）main でもスキャンは通るが、main の後段（`rewrite_everywhere` の `f.text()`、
  `c:f` の `n.text()`、`collect_registered_formulas`）は連結後のテキストを見るので書き換えるか拒否する。本 PR はその後段を
  `skipping.is_quiet(part)` で飛ばすため、この差が出る。PR 本文と ADR note の「decoded value's characters in `R` are literal
  characters of the raw part, in order」は、要素の境界（タグ）が run の途中に入る場合を落としている。
  （ワークシートで `Data` 名だと `sheetData` に `data` が含まれて quiet にならず再現しない。コーパスの 8 名中 `Data` の
  ワークシート系ケースはこの理由で常にスキャンされており、名前の選び方で穴が見えにくくなっている。）
  入力はスキーマ上不正だが、ロスレス往復のライブラリとして受理して開けるもので、PR は「No behaviour change」を主張している。
- 修正案: run の検索対象を「生テキスト」と「タグを除いた文字データの連結（`<`…`>` を取り除いたもの）」の両方にする
  （どちらかにあれば quiet にしない。O(n) で済む）。あるいは要素テキストの途中に開始タグ/空要素タグがある part を
  hazard として常にスキャン。コーパスに `{前半}<x/>{後半}` の綴り（ワークシート・グラフ・DV・CF）と、`sheetData` 等に
  部分一致しない名前（例: `Qux`）を足し、上の 4 ケースが On/Off 一致になることを確かめる。

### m1（Minor）: 解析できない pivot cache を quiet でも読む例外にテストが無い
- 根拠: `rewrite_raw_sheet_names` の `if !pivot && quiet.contains(&p)` を `if quiet.contains(&p)` にする手書き変異
  （pivot も quiet なら飛ばす）で、`cargo test -p ooxml-xlsx --lib`（journal を除く 388 件）が全部通る。
  「a pivot cache this version cannot parse」の拒否は main でも未テストで、本 PR はそれを残すために分岐を足したのに
  守るテストが無い。挙動は正しい。
- 修正案: 名前を含まない、解析できない pivotCacheDefinition（`worksheetSource` を含む）を持つブックで rename が
  `Err` になり、バイト一致であるテストを足す。

## 確認したこと（問題なし）
- 手書き変異（env で切り替え、コミットしない）: A) case fold を外す（`text.contains(run)`）→
  `prefilter_agrees_with_the_full_scan_on_the_fixed_corpus` ほか 3 件で落ちる。B) 区切り文字で分けず畳んだ名前全体を needle に
  する → 同 3 件で落ちる。C) `_xHHHH_` の hazard 判定だけを外す → corpus テストと
  `spellings_that_hide_the_name_from_a_raw_search_are_not_skipped` で落ちる。D) 上記 m1 は生存。
- 綴りのプローブで On == Off: 全角（`ＤＡＴＡ` と `Ｄａｔａ`）、トルコ語 `İ`、ギリシャ語の語末シグマ（`ΑΣ!` と `'ας'!`）、
  `ß`/`STRASSE`、属性値中の空白、inlineStr、`\r` を含む数式、API で `set_formula` した直後の rename（`read_part` は dirty な木を
  直列化して返すので quiet 判定は現在の状態に対して行われる）。fold と per-character fold の同値性（語末シグマを除く）は
  全 `char` を回すテストがあり、議論も正しい。
- 名前と無関係な拒否が quiet 化で消えないか: rename の `scan_part` は `edit` 付きなので `unknown_position` は無効、
  `rewrite_formula` は mention が無ければ `Ok(None)`、解析できない part の拒否はどれも生テキストへの `mentions_prefix` 次第。
  M1 以外に差は見つからなかった。
- 時計: 追加された phase timer は `tick`/`prof` 経由で、非 test では `Tick` はユニット構造体、`prof` の本体は `cfg(test)`。
  ライブラリ経路に新しい `Instant::now`/`SystemTime::now` は無い（`Workbook::new` の `SystemTime::now` は main からある）。
- 既存失敗の主張: `oracle1_with_chart_sheets` の seed `cc 74d23ebc…` を main 0d4213ab の worktree で
  `proptest-regressions` に一時的に足して回すと、同じ種類の失敗（`[cache/deps] cache: Sheet1!E2 keeps a <v> but Sheet1!A2 changed
  in content`、`_xlfn.SEQUENCE(3)` を含み、Rename/Delete なし）で落ちる。縮小後のセルは違う（PR は G2）が同じ不具合で、本 PR とは無関係。
  別の `[codex]` Issue にする、という PR の提案に同意。
- 干渉: 同じファイルに触る open PR は #276（2026-12-04 以降更新なし）のみ。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
