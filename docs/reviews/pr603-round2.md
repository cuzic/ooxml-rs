# PR #603 レビュー（Opus, round 2）

対象: perf/xlsx-delete-sheet-narrow @ c59d4f8a

## 結論（先に）
converged: yes。M1 は直った。`select_tab` の prefilter はコードからも文書からも消えた。round 1 の 3 入力に、別の壊れ方 5 種を足して確かめた。
どの入力でも、hide・veryHidden・delete の結果（`Err` か `Ok` か）は sheet4 のパース結果と一致した。
m1・n1 の設計変更（`views_only` を `select_tab` の戻り値にして `commit_with_views` へ直接渡す）も正しい。
`select_tab` の後で worksheet を stage し直す経路は、2 つの caller のどちらにも無い。残りは nit 2 件。

## 前ラウンドの解消状況
- M1: 解消。`scan::lacks_tab_selected`、`TAB_OFF`、`TAB_SKIPS`、`OOXML_TAB_OFF`、ADR-0009 の note、`select_tab_prefilter_tests.rs` を grep し、どれも残っていない。
  回帰テストは `select_tab_tests.rs` にある（3 入力 × hide Data／hide Host、Err ⇒ byte-identical）。
  追加のプローブは手元だけで実行し、コミットしていない。sheet4 にだけ入れて、hide Data、hide Host、veryHidden Data、delete Data を試した。
  | 入れたもの | sheet4 のパース | 4 つの op |
  |---|---|---|
  | `&nope;`（未宣言の実体参照） | Err | 4 つとも Err |
  | `xmlns:p=""` | Err | 4 つとも Err |
  | `<xmlns:x/>` | Err | 4 つとも Err |
  | `&#0;` | Err | 4 つとも Err |
  | `a="1"b="2"`（属性の間に空白が無い。quick-xml は受け入れる） | Ok | 4 つとも Ok |
  | `<extLst/>`（対照） | Ok | 4 つとも Ok |

  Err ⇒ byte-identical も全件で assert した。main の `select_tab` は、対象の worksheet をすべて `xml_part` でパースする。
  このプローブの判定基準「op が Err ⇔ パースが Err」は、main の挙動と同じ。
- m1: 解消（設計で消えた）。`Change::views_only` と `Change::doc` の `remove` は無くなった。
- n1: 解消。`Change::stage` に第 2 の規則は無い。`finish` に渡す `Change` の `docs` は空（`..Change::default()`）。
- n2（round 1、`maps_sheets` の `is_none_or`）: 未対応。nit なので follow-up でよい（下の n2）。

## 重点項目の確認
- **(a) select_tab は本当に最後か**: caller は `set_sheet_state`（1385 行）と `delete_sheet`（2131 行）の 2 つだけで、main と同じ。
  rename、move、add は main でも `select_tab` を呼ばないので、集合は関係しない。
  - どちらの caller でも、`select_tab` の直後が `commit_with_views` で、間に文は無い。
  - `commit_with_views` は、`touched` を計算する前に `stage_shared_string_count` と style removal の `add_replaced` を呼ぶ。
    `stage_shared_string_count` が stage するのは sharedStrings だけで、`add_replaced` は読むだけ。
  - `steps` の中は `remove_parts` だけ。`finish` の `Change::stage` には `docs` が渡らない。
  - 並べ替えで `select_tab` より前に移ったのは、`listed`、`stage_app_xml`（app.xml）、`keep`、`removed_table_max` だった。
    どれも worksheet を stage せず、`self` も書き換えない。そのため、`select_tab` が Err で抜けても、パッケージは変わらない。
- **(b) 他の op での集合の扱い**: `set_sheet_state` は `narrow` を設定しないので whole rebuild になる。`touched` は読まれず、集合は実質的に捨てられる。
  集合が効くのは `delete_sheet` の narrowed rebuild だけである。
- **(c) fresh open との一致**: 持ち越す条件は round 1 と同じ「`select_tab` が初めて stage した part」（`fresh`）である。round 1 で `verify_narrow` による一致を確かめた範囲は変わっていない。
- **手書き変異（自分で入れ、実行後に戻した。`select_tab narrow delete sheet_state hide` の lib テスト）**:
  1. `select_tab` でパースの失敗を飲み込む（`None => match self.pkg.xml_part(part) { Ok(d) => d, Err(_) => continue }`）。
     → `hiding_a_sheet_still_refuses_an_unparsable_worksheet_elsewhere` で落ちた（kill）。delete のテストは pass した（rewrite pass が先にパースするため。round 1 の分析どおり）。
  2. `fresh = false && …`（集合をいつも空にする）。→ `a_sheet_staged_only_for_tab_selected_keeps_its_state` で落ちた（kill）。
- **時計**: main からの差分の追加行に `Instant::now`／`SystemTime::now` は無い。`views_only_off` は、テスト以外では `false` を返す。
- **merge-tree**: origin/main とは衝突しない。

## Findings

### n1（nit）: PR タイトルが古い
タイトルは「select_tab skips sheets without tabSelected」のままだが、この prefilter は round 2 で外れた。squash や merge のメッセージに残るので、マージ前に直す（例: 「delete_sheet takes the narrowed rebuild; tab-only staging is not a touch」）。

### n2（nit）: round 1 n2 は未対応（`maps_sheets` の `is_none_or`）
`rebase.rs:124`。part を持たない旧シートは、到達しないので害は無い。doc comment に 1 行足すか、`is_some_and` にする。follow-up でよい。

（参考）「`select_tab` を最後に呼ぶ」は doc comment で決めた約束で、型や assert では強制していない。caller が 2 つだけなので今は十分である。3 つ目の caller を足すときは、この PR の (a) の確認をやり直す。

## 他の open PR との干渉
#600 と #601 は `sheet_ops/mod.rs` に触れる。#276 は古い PR である。マージ時に、merge-tree で衝突を、grep で `commit(` のシグネチャと `select_tab` の呼び出しを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
