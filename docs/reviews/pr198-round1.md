# PR #198 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1a @ 08d6a37c2b2bf148370f3672f969e3467255dfcc

## 結論（先に）
§7.2 の手順順（空ログ → stale mark → R3 → R4（sst → styles）→ C5 → C7 → 1 回の `to_bytes` → reopen → swap）は ADR どおりで、
swap 以降に失敗しうる処理はない。保存後の shadow は出力を新しく開いたものと等しく（後のセッションでの sst/xf の重複除去も一致）、
2 セッション目の故障注入（Err/panic を全 SaveStep で）でも Base・ログ・commit mark は変わらず、retry は同じバイトを返した。
poi の regression seed は P の比較規則の調整で直ったもので、実装の欠陥を隠してはいない。
converged: yes。Blocker/Major はなく、Minor 2 件と nit 1 件。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしていない）
- `cargo test -p ooxml-xlsx --all-features --lib journal::` は 132 passed。J0 の oracle1 / fixed / r2 / poi と、
  `Deferred` に切り替えた後の keys も含む。
- **sequential との比較**（oracle fixture と group fixture の 17 通りの op 列）: 差はすべて ADR が意図したもの。
  - `sst/@count`: `num(B1,3)` で t="s" セルが 1 つ減ると、Journal は `count="2"`（R4: Base の count + t="s" セル数の変化）、
    sequential は古い `3` のまま。ADR 上は Journal が正しい。
  - sst/xf の番号: R4 の canonical order（最初に参照された順）になる。たとえば `B1="other"` が `E2="new"` より前に来る。
  - 復元されたセルではキャッシュが残る: `formula(C1,"A1*3")`→`formula(C1,"A1*2")`、`formula(A5,"1+1")`。
    これは owner 決定 (a) のとおり。書き戻し（`A2` 7→1、`E1` 1→30）は seed にならないので、従属セルの `<v>` が残る（履歴独立）。
  - `remove_formula(A5)` は C7 により `<c r="A5"/>` になる（sequential は `<c r="A5"></c>`）。
  - workbook.xml（`fullCalcOnLoad`）と calcChain の有無は全ケースで sequential と一致した。
  - hand-off（`D2` を書いた後の `A2`/`A3`）、shared 式の master の再書き込み、array `G2:G3` の strip、
    style-sensitive（`CELL("format",A3)`）のもとでの書式の seed は、同じセッション内でも保存をまたいでも sequential と一致した。
- **2 セッション目 = 新しく開いた出力**: 文字列と塗りを s1 で入れて保存し、s2 で同じ文字列（"new"、Base の "other"）と
  同じ塗りを別のセルに書いた。live の Journal、`Journal::open(out1)`、`seq(out1)` の 3 つでバイトが一致した。
  3 セッション目に書いて戻すと出力は s2 と同じで、空の save を 2 回続けても同じバイトになる。sst part の無い Base でも、
  書いて戻すと Base と同一で、s2 も live と fresh で一致した。
- **2 セッション目の故障注入**（group fixture。s1 は hand-off、新しい文字列、新しい式）: FinishCalc/Compact/Canonical/Serialize/Reopen/Swap
  のそれぞれで Err と panic を起こした。Base は `out1` のまま、ログは s2 の長さ、commit mark は 3 のままで、retry は参照と同じバイトを返し、
  その後の書き戻しも参照どおりだった。
- **poi seed**: `cc 3bc4a650… # shrinks to [Write(Ws(0), [(Dim(0, 0, 0), Formula("A1*2"))], false)]`。
  `sequential_equals_shadow_on_the_poi_fixtures` が出したもので、fixture は `52348.xlsx`（`calcPr` が無い）。
  `project.rs` を main の版に戻して `OOXML_J0B_POI_CASES=1` で走らせると、`52348.xlsx: P differs at xl/workbook.xml` で落ちる。
  原因は次のとおり。sequential は `<calcPr fullCalcOnLoad="1"/>` を新たに作る。P はこの属性を除くので空の `calcPr` が残る。
  `Deferred` の shadow は保存前に `calcPr` を作らない。PR の修正（属性の無い空の `calcPr` を P から除く）を入れると通る。
  P はもともと flag を比べない設計で、比べるのは保存側の述語（J1b）なので、隠しているのではなく P の定義の一貫した拡張と判断する。
  キャッシュと calcChain も P の外にあるので、`Deferred` への切り替えで保存前の P 比較が弱くなることはない。

## Findings

### m1（Minor）: reopen のたびに `base_sst_counts` が全シートをもう一度読んで走査する
- 根拠: `commit.rs` の reopen 部分は `open_shadow`（`Workbook::from_bytes` が census のために全シートを走査する。`workbook.rs` L974-975）
  の後に `base_sst_counts()` を呼ぶ。こちらは `census_sheet_parts` ごとに `read_part` と `scan_sheet` をやり直す（`registry/strings.rs` L307-309）。
  つまり (A′) の save 1 回で、出力の全シートを展開して走査する処理が 2 回走る。新しい Base の `entries`/`refs`/`count` は、直前の
  `compact_sst` が数えた値（`counted`、残った item 数、書いた `@count`）と同じはずである。計測値 6.76〜7.07x と見積もり 4.64x の差の一部は
  ここにあると思われる（未計測）。gate ではない。
- 修正案: `compact_sst` が数えた値から新しい `BaseSstCounts` を返して使う。少なくとも、この走査の時間を oracle 10 の内訳として記録する。
  C6 で reopen が無くなるので、その時点で消えるならそれでもよい。

### m2（Minor）: oracle 3 の save 行が 1 セッション目だけを試している
- 根拠: `a_failed_or_panicking_save_changes_nothing_and_a_retry_gives_the_same_bytes` は Base = 元の fixture で走る。
  保存後のセッション（commit mark ≠ 0、Base = 出力、reopen 済みの shadow）での故障と、replay による復旧を試すテストが無い。
  上のプローブでは挙動は正しかった。
- 修正案: 同じループを 1 回保存した後のセッションでも回す（hand-off と新しい文字列を含む s1 の後）。

### n1（nit）: `CalcInputs` の `cached` に対する `debug_assert!` は、何も push しないので常に真
- 根拠: `calc_inputs` は `cached` に一度も push しない。owner 決定 (a) を書き残すことはできているが、検査にはなっていない。
- 修正案: assert をやめて、コメントと ADR の note に任せる。`cached` を供給する呼び出しが追加されたときに落ちる場所（`op.rs` の分類など）に置く案もある。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
