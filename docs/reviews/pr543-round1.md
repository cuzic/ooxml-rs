# PR #543 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-chartsheet @ 043fe0a4e8148d0a7ba5b3a3c97503bccbcd5385

## 結論（先に）
converged: yes。チャートシートの bundle（chartsheet・drawing・chart・それぞれの rels）を読む派生状態は無い、という主張を
コードとプローブで確かめた。プローブ 4 系列・計 27 save（チャートシートを先頭に置く、並べ替える、3-D 範囲の間に動かす、
2 枚追加して片方を消す、truncate をまたぐ、ワークシートのチャートとチャートシートを両方持つ Base）は、Reopen と出力が
バイト一致し、save ごとの白箱比較（例外の追加なし）と oracle 13 の compare も通った。Blocker/Major は無い。
名前付きの変異 1 つが正しさではなく方針を固定していることだけを Minor とした。

## 前ラウンドの解消状況
初回ラウンド。

## 確認したこと
- **派生状態の読み手**（`rebase.rs::rebuild_derived`, `workbook.rs::Loaded::load` / `formula_census`, `sheet_ops/mod.rs`）:
  - シート一覧・id・種類・位置・`first_visible`・`Env`（名前の scope を含む）は `read_workbook` が workbook part から読み直す。
    `SheetEntry` は name/sheet_id/part/kind/visible だけで、チャートシートの part を読まない。`same_sheets` は位置ごとに
    part と kind を比べるので、census の slice を位置で写す前提は保たれる。
  - census はワークシート・マクロ・ダイアログだけを走査し、チャートシートは飛ばす（`formula_census`）。orphan 走査は
    ワークシート系の content type / rel type だけが対象で、チャートシートの増減では変わらない。
  - `removed_sheet_ids` は fresh open では空、rebase でも消す（既存のコード。今回は変異用のフックを足しただけ）。
    `reserved_sheet_ids` は workbook part・customWorkbookViews・calcChain をその場で読むので、次の sheet id は Reopen と同じ。
  - `objects`・`table_high_water`・`table_names`・comment/vml の記録は rebase でリセットされ、白箱比較の対象。
    drawing/chart の名前は package から次の空き番号を取る。contexts と indexes は位置キーで残るが、白箱比較が
    fresh 側に同じキーを読み込ませて比べる。
  - グラフは `disturbed` が空で置換されたシートが無いときだけ残り、白箱比較が `Graph::build` と比べる。
    `add_chart_sheet` は `rebuild()` で終わる。
- **bundle の計算**: 出力が持つ状態（rels）から、チャートシートが届く part だけを集める。chart の rels や
  chartStyle/colors、userShapes、埋め込みデータ、チャートシートの drawing 以外の rels、`docProps/app.xml`
  （`stage_app_xml` が触る）は bundle に入らない。これらが再描画されると unvouched になって Reopen に落ちるので安全側。
  比較は `eq_ignore_ascii_case`。
- **プローブ**（コミットしない。`journal/tests/rebase.rs` に一時追加し、Reopen と Rebase で save ごとの出力を比べ、
  `check_shadow` と `compare` を通した）:
  - front: 位置 0 にチャートシート（ワークシートの位置がずれる）、後ろのシートへの書き込み、行挿入、`mv(0,2)`、削除、
    削除後の書き込み。7/7 が rebase。
  - two: チャートシート 2 枚、1 枚目を削除、空いた名前に 3 枚目と `Sheet1` の rename、ワークシート追加、2 枚削除、
    もう 1 枚追加。7/7 が rebase。
  - 3d: `position_workbook`（`SUM(Sheet1:Sheet2!A2)`、defined name、calcChain）で、3-D 範囲の間にチャートシートを
    移し、先頭へ移し、3-D 数式を書き、削除する。グラフが動く書き込み付き。7/7 が rebase。
  - truncate: チャートシートを足して save → 削除と追加と書き込み → commit mark へ truncate → 別のチャートシートを
    追加して save。Reopen した出力に同じ操作をしたものとバイト一致、白箱比較も通った。
  - ws-chart base: ワークシートのチャートとチャートシートを両方持つ Base で、書き込み、チャートシート追加、
    `Sheet1` の rename（両方のチャートが再描画される）、削除、追加。rename の 1 回だけ Reopen に落ち（期待どおり）、
    ほかの 5 回は rebase、出力は一致。
- **変異**: 名前付きの 3 つはそれぞれのテストで落ちる。手で考えた「chart sheet の rels / drawing の rels を bundle から
  外す」は、再描画された part が unvouched になり `chart_sheets_across_saves_are_rebased` の「fall back 0」で落ちる。
- テスト: `cargo test -p ooxml-xlsx --lib journal::tests::rebase` 39 passed。フォールバック件数と 100k の計測は
  再実行していない（release の長時間実行。CI と PR 本文の数値を読んだ）。
- **100k 行の 7.8x**: `add_chart_sheet` は `apply_registry_edit(.., rebuild)` で終わり、registry・contexts・indexes を
  捨てる。ワークシート追加（`finish`）はそうしない。save の R4 が registry を全シートの走査で作り直す、という説明は
  コードの形と合う。編集側の follow-up でよい（プロファイルは未実施）。
- 他の open PR（#507, #497, #491, #276, #196）で `rebase.rs` や `journal/tests/rebase.rs` に触るものは無い。

## Findings
### m1（Minor）: `mutant_rebase_vouches_every_drawing_is_killed` は正しさの変異ではなく方針の固定
- 根拠: `VOUCH_EVERY_DRAWING` を立てて ws-chart base の 6 save（ワークシートのチャートが再描画される rename を含む）を
  回すと、6/6 が rebase され、出力は Reopen と一致し、白箱比較と compare も通った。drawing/chart を読む派生状態が
  無いので、名前で保証しても状態は壊れない。このテストが落とすのは `a_worksheets_chart_is_declined` という方針の
  主張だけ。ADR (d) はこれを「stale な状態を作る変異」と同列に並べている。
- 修正案: ADR (d) とテストの doc で「方針の固定（正しさは変わらない）」と書く。ワークシートのチャートを bundle に
  入れる拡張は、画像（media・ObjectState）とあわせて次の widening で検討してよい。

### n1（nit）: PR 本文の「charts, their rels」
- 根拠: `chartsheet_bundle` は chart の rels（`xl/charts/_rels/chartN.xml.rels`）を入れない（コードの doc comment は正しい）。
  入っていなくても再描画されれば Reopen に落ちるだけ。
- 修正案: 本文を doc comment に合わせる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
