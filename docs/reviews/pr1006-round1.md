# PR #1006 レビュー（Opus, round 1）

対象: perf/xlsx-phase6-read @ 47df5f81cbcf44c5b4c7ee2f3d7e6837a18ee6a9

## 結論（先に）
open（`reuse` なしの `Loaded::load`）で第 1 可視ワークシートを census の前に parse し、census が #655（#667）の
`census_tree` 経路でその木を歩くようにする 8 行の変更。木の走査とテキスト走査の等価性は #667 の機構と
`VERIFY_CENSUS_TREE` がそのまま担保し、今回はそれが全テストの open で走るようになった。公開挙動（open のエラーとその順序、
保存バイト、`Err ⇒ byte-identical`）は変わらない。converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **等価性**: `scan_sheet`（quick-xml）と `scan_parsed_sheet`（木）は同じ `SheetScan` を共有し、違いは入力の供給だけ。
  コア parser は CDATA を `RawItem::Text` にし、実体参照は同じ 5 種と文字参照だけを解決して、ほかはエラーにする。
  コメントと PI は Markup にし、属性値は `normalized_value` で正規化する。UTF-16 と DTD はどちらも拒否する。
  木の parse が失敗すると part は `Raw` のままで、`census_tree` は `None` を返してテキスト走査に落ちる。
  parse の拒否のほうが広い（エンコーディング宣言、未束縛の接頭辞、深さ 256）が、その場合はテキスト走査になる。
  プローブ（コミットしない）: 先頭シートを hidden にしたブックで、第 2 シートに次を入れた。BOM、XML 宣言、ルート直下のコメントと PI、
  `f` の中の CDATA・`&amp;`・`&#x41;`・コメント・PI で分割されたテキスト、shared（master と child）、
  未知の名前空間の属性を持つ array、未知の名前空間の `u:c`/`u:f`、`mc:AlternateContent` 内の `c`、
  extLst の `xm:f`、`t=" str "`、未知の `cm`。census のダンプは `OOXML_CENSUS_TREE_OFF` と一致し（`UnknownCellMetadata`
  の block も同じ）、木の走査は 1 回だった。`VERIFY_CENSUS_TREE` は FCell の `text` も比べ、これも通った。
  `mc:AlternateContent` 内の `f` と `u:c` 内の SML `f` は、どちらの経路でも同じ `ScanFailed` になった。
- **chart / dialog シートと「可視シートなし」**: `first_visible` は `kind == Worksheet` のシートだけを選ぶ。
  該当するシートが無ければ parse しない。可視シートが無い場合は、その前の `NoVisibleWorksheet` で open が止まる。
- **エラーの同一性とタイミング**: parse の `Err` は捨てる。`ensure_parsed` は失敗したときに状態を変えないので、
  census の `read_part` と `load_context` の `xml_part` は前と同じ順序で同じエラーを返す。parse は
  `load_context` が直後に（同じ `parse_options` で）行うものを前倒ししただけである。メモリのピークは「木と census」で、前と変わらない。
  census だけを行う open（ストリーミングなど）は無い。`Loaded::load(None)` を呼ぶのは open と非 narrow の rebuild と
  test-only の `verify_narrow` で、どれも直後に `load_context` を呼ぶか、そのシートをすでに parse している。
  `Replaced` の part は `ensure_parsed` が `Err` を返し、状態を変えない。
- **保存バイト**: 「Parsing alone never changes the saved output」（`Package::xml_part` の契約）に加え、
  clean な木の `read_part` は `doc.source()` を返す（ADR-0032 G1）。局所性には影響しない。
- **`VERIFY_CENSUS_TREE`**: `cfg(any(test, feature = "test-support"))` で既定 on。`ooxml-xlsx-oracles` は
  `test-support` で依存するので oracle でも on になる。off にするのは `journal/measure.rs`（計測）と、tables の
  `TableNoEpoch` 変異の 1 か所だけ。比較は走査の結果、`cells`、block を含む census のダンプで、差があれば panic する。
  この PR で全テストの open が対象になり、差分チェックの範囲はむしろ広がった。
- ローカル: `cargo test -p ooxml-xlsx --all-features --lib -- census open_walks_the_first_sheets_tree`
  とプローブが通った（既存の変異 `mutant_census_tree_dropping_text_is_killed` も落ちる）。レビュー時点で CI の
  `test, clippy, codegen --check` は pending、ほかのジョブは緑。

## Findings

### m1（Minor）: テストが「第 1 **可視**シート」を固定していない
- 根拠: `book()` は先頭シートが可視なので、`first_visible` を `Some(0)`（`sheets[0]`）に替える変異が生き残る。
  その変異では、先頭が hidden で巨大なシートのときに、誰も触らないシートを open で parse する（結果は変わらず、時間とメモリが増える）。
- 修正案: 先頭を hidden にしたブックで `CENSUS_FROM_TREE` の増分と、walk したのが可視シートであることを確かめるケースを足す。

### n1（nit）: コメントと PR 本文が、非 narrow の rebuild も対象になることに触れていない
- 根拠: 条件は `reuse.is_none()` で、open のほかに非 narrow の rebuild（`workbook.rs` の `rebuild_with_empty`）と
  `verify_narrow` も通る。どちらも直後の `load_context` かすでに済んだ parse と重なるので無害だが、
  「open で」「`reuse` がある rebuild には触れない」という書き方では、その範囲が読み取れない。
- 修正案: コメントに「`reuse` のない load（open と全体の rebuild）」と書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）。マージは CI の `test, clippy, codegen --check` が緑になってから。
