# PR #631 レビュー（Opus, round 1）

対象: impl/xlsx-journal-tab-color @ 6d1bce22a571afb66e7890839de0157a8d1d6e9f

## 結論（先に）

Blocker・Major は見つからなかった。no-op の判定 `tab_color_is` は、呼び出しと同じ検査を同じ順序で走らせ、
呼び出しが書く属性（キーごとの最初の値、`TAB_COLOR_KEYS` の 5 つ、それ以外の属性は見ない）と比べている。
属性の書き方を変えた 12 通りのプローブで、Journal の保存と逐次側の出力がバイトまで一致し、oracle 1（`finish_live`）も通った。
views-only の扱いは #603 の `tabSelected` と同じ論法で成り立つ（`sheetPr` を読む census・context・`SheetIndex` は無い）。
テストの穴が 1 つ（m1）。手書き変異の 1 つが PR のテストと生成器の両方をすり抜ける。converged: yes。

## 前ラウンドの解消状況

初回レビュー。ADR round 1 の m3（色を Base に戻す呼び出しも記録する）は `a_colour_set_and_removed_logs_both_and_saves_the_base_in_p`
（`barrier_seqs == [1, 2]`）で確認した。m4（呼び出しの `Keep` をそのまま渡す）は `change.keep = keep` のままで、
`a_style_scan_name_in_the_value_drops_the_style_registry` で確認した。

## 確かめたこと

- **no-op の判定と実際の呼び出しの一致**（プローブ。Journal の保存と、逐次の `Workbook` の `to_bytes` を比べ、さらに `run(..).finish_live()`）。
  Base の `sheet1` に既存の `tabColor` を置き、同じ色を付けてからセルを書いた:
  単引用符 `rgb='…'`、文字参照 `&#x30;`、`=` の前後の空白、属性の順序（`tint` `theme`）、未知の属性 `foo="1"`、`xml:space`、
  接頭辞付きの `x:sheetPr/x:tabColor`、`sheetPr` が 2 つ（最初に色がある／最初が空で 2 つ目に色がある、のそれぞれに空リスト）、
  中身の無い `<tabColor/>` に空リスト（記録される）、style scan 名を含む値 `rgb="numFmtId"` に同じ値、
  既存の `{rgb, tint}` に `{rgb}`（記録される）、付ける→同じ色→別シート→外す→もう一度外す。
  12 通りすべてで、バイトが一致し、oracle 1 も通った。no-op で seq を取らない経路が、逐次側と違う出力を生む例は無かった。
  逐次の no-op 呼び出しは style registry を落とすが、Journal 側は残す（`numFmtId` の例）。それでも出力と oracle 1 の
  キャッシュの述語は一致した。registry はキャッシュなので、残しても誤りにはならない。
- **拒否の順序**: `apply_barrier` は `worksheet_by_index`（シートの範囲と chart sheet）を先に、`tab_color_call`（キー、guard、
  シート、`NotAWorksheet`）を後に見る。`tab_color_noop` も同じ順序で、`accept_inner` の前にある Journal 側の拒否
  （`Unsupported`）は `SetTabColor` には当たらない。no-op の経路が `accept` の拒否を飛ばす例は無い。
  `tab_color_is` は読むだけで poison しない（`xml_part` の parse 失敗は `Op` になり、逐次側の `change.doc` も同じく失敗する）。
- **views-only**: `sheetPr` を読む非テストのコードは、`range.rs:349`（`filterMode`、編集のときに木から読む）、`layout.rs`
  （読み取り API、木から読む）、`locations.rs:360`（`codeName`、rename の走査）だけ。どれも census・context・`SheetIndex` に
  キャッシュされない。`SheetIndex` が持つのは `sheetData` の子の数と行だけで、`sheetData` の位置は持たない。
  テストでは `VERIFY_VIEWS_ONLY`（保存時に copy した census と走査した census を比べる）と `verify_narrow` が走る。
  `views_only_original` は `Parsed` の状態のときだけ真で、`reads_original`（style scan memo）は dirty な木を読み直す。
  そのため、scan 名を入れた views-only のシートでも memo は古い値を返さない。
- **PR が書いた 2 つの挙動**: 空の `<sheetPr/>` が残るのは、逐次の呼び出しの既存の挙動で、両側とも同じ（スキーマ上も正しい）。
  2 回目の色付けで最初のシートが replaced になる件は、census を読み直す側に倒れるだけで、遅くなるが正しい。どちらも正しさの問題ではない。
- **公開 setter**: 検査の本体は `tab_color_call` に移っただけで、順序と戻り値は同じ。編集の内容も同じ。
  変わったのは rebuild（identity の narrow と views-only）だけ。`Err` は stage の前に返るので、出力はバイト単位で同一のまま。
- **replay / truncate / recover**: 記録はシートの id で、replay は今の位置から名前を引いて逐次の呼び出しを流す（変異
  `TabColorByIndex` が落ちる）。barrier は fast にならないので、truncate は replay を通る。fault のテストは
  `StructuralApply`・`StructuralRebuild` で `Internal`、seq は n+1、twin と一致する。
- **他の PR との干渉**: #629（R2、`SavePolicy` を消す）は `journal/mod.rs`、`tests/{measure,mod,oracle1,read_counts}.rs` に触る。
  `git merge-tree` では衝突しない。T の新しいコードは `SavePolicy` を使っていない。

## 手書き変異（PR の 3 つとは別）

| 変異 | 内容 | 結果 |
|---|---|---|
| `no_tint` | `tab_color_is` が `TAB_COLOR_KEYS[..2]`（`rgb` と `theme`）だけを比べる | 落ちる: `the_same_colour_again_is_not_logged`（`[rgb, tint]` が記録されない） |
| `subset` | `tab_color_is` が、呼び出しが渡したキーだけを比べる（既存の `tabColor` にあって呼び出しに無いキーを見ない） | **生き残る**（`tab_col`・`history`・`the_structural_generator_draws_tab_colour_ops` の 48 件がすべて通る）。プローブ「既存の `{rgb, tint}` に `{rgb}`」では、Journal は記録せず、逐次側は `tint` を消す。バイトが違い、oracle 1 も落ちる → m1 |

## Findings

### m1（Minor）: 既存の色が呼び出しより多くのキーを持つ場合を、テストも生成器も作らない

- 根拠: 変異 `subset`（上の表）が生き残る。oracle 1 の `TAB_COLORS` と oracle 11 の `COLORS` には、空でないリストで、
  ほかのリストのキーの真部分集合になるものが無い（`{theme, tint}` の後に `{theme}` や `{tint}` を引くことがない。
  `[rgb, rgb]` は重複キーで、部分集合にはならない）。`the_same_colour_again_is_not_logged` は、`[rgb, tint]` を記録する例
  （上位集合）しか持たない。今のコードは正しい（同じプローブで、記録されてバイトが一致する）。ただし、§4 の「same keys」の
  半分を守るテストが無い。
- 修正案: `the_same_colour_again_is_not_logged` の「記録される」側に、`[rgb, tint]` を付けた後の `tab(0, GREEN)` を足す。
  あわせて `TAB_COLORS` に `&[("theme", "4")]` を足す（`{theme, tint}` の後に引かれる）。

### n1（nit）: oracle 11 の kind 8 が置き換えたのは「重複」ではない

- 根拠: ADR の note と `history.rs` のコメントは「duplicate row break」と書くが、置き換えた枝は `AddRowBreakSpan`（範囲つき）。
  kind 11 は範囲なしの `AddRowBreak` なので、oracle 11 は範囲つきの改ページをランダムには引かなくなった
  （固定ケース `history.rs:1038` と oracle 1 の `BGen::Break` には残っている）。カバレッジの減りは小さい。
- 修正案: kind 8 を `v` の偶奇でタブ色と `AddRowBreakSpan` に振り分けるか、note の「duplicate」を「row break with bounds」に直す。

## CI

レビュー時点で、Rust の `test, clippy, codegen --check` は pending。ほかのジョブ（Python ×2、XLSX/PPTX パッケージ、libreoffice、
読み戻し各種）は緑。マージの前に Rust のジョブが緑であることを確かめる。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
