# ADR-0033 レビュー（Opus, round 5）

対象: PR #638 `plan/xlsx-deferred-row-moves` @ `f891bfda`（ADR 本文 revision 5、spike section F）。コードの確認は
merge-base `6c35b6ae` の `crates/ooxml-xlsx`。main `c680fe60` までの差は journal の `public.rs` と chunked のテストだけで、
この ADR が依る箇所に触れない。プローブは使い捨てのクローンで走らせた（コミットしない）。

## 結論（先に）

rev 5 は round 4 の M2 を (a) で受けた。census は plan の `FormulaEdit` と strip の位置から更新し、tree を読まない。
`apply_registry_edit` が編集中のシートに書くものを、コードで 1 つずつ照らした。strip、`apply_formulas`、`renumber`、
`remove`、`features.rewrite`/`finish`（`sheetData` には入らない）、`SharedStrings::apply` である。そのうえで §3 の規則は
whole rebuild と一致する。plan に現れずに census を変える書き込みは見つからなかった。費用（S7）も、§9 の
「main より遅くない」という守りも検証できる。

一方で、round 4 の M1 は前提が誤っていた。ambiguous なグループが workbook のどこかにあれば、行 op は**必ず** `Err` で
拒否される（プローブで確認）。そのため、rev 5 が §7 に足したテスト（`Ok` を期待している）は main と矛盾する。
変異 `AmbiguityLost` も殺せない（m1）。挙動は安全側で、`ambiguous_group` の引き継ぎ自体は正しい（自明に `false`）。
文書とテスト仕様の誤りなので Minor とする。

**converged: yes**（Blocker 0 / Major 0）。

## 前ラウンドの解消状況

- M1（per-cell の読み直しが `ambiguous_group` を落とす）: 読み直しがなくなり、解消した。ただし、round 4 の再現と
  rev 5 の根拠の文・テストには誤りがある（本ラウンド m1）。
- M2（行ごとの式を毎回読み直す。§8/§9 が成り立たない）: **解消**。
  - 更新は O(書いたセル) で、tree を読まない。§8 は S7（14–26 ms）で書き直された。
  - §9 は、1 回目と 2 回目の op（既定の policy と Journal）が main より遅くないことを受け入れ条件にし、守りも置いた。
- m1（`wrapped_grid`）: **解消**。フォールバック、テスト、変異 `WrappedGridMoved` が入った。
  - このフォールバックは、`<row><x:wrap><c/></x:wrap></row>` の入れ子の `c` が renumber されずに残り、whole load で
    `RowMismatch` の block が立つ場合（`census.rs` の 2 つ目の `"c"` の腕）も同時に塞ぐ。
- m2（位置による strip、`vm_cells`、`FormulaEdit` の全フィールド）: **解消**。
  - `strip_cells` は `v`・`is`・`t` を消し、`vm`・`cm` は残す。だから `has_cache`/`spill_error` を下げ、`vm_cells` と
    `dynamic` を変えない、という規則で正しい。
  - kind の再導出（`master = range.is_some() && !text.is_empty()`）は、候補の昇格・detach・`ref` の除去
    （`Some(None)`）で scan と一致する。
- m3（変異を殺す fixture）: **解消**。
- n1: **解消**。

## Findings

### m1（Minor）: ambiguous なグループがあると、行 op は workbook 全体で拒否される。§3 の根拠と §7 のテストは、それと食い違う

- 根拠:
  - `precedents_of` は、`ambiguous_group` のセルに `Prec::Everything` を返す（`graph.rs:166`）。
  - `plan_formulas` は、`Everything` を、シートによらず `reads_band = true` とする（`grid.rs:762-771` 付近）。
  - そのため、ambiguous なグループは編集中のシートにあってもほかのシートにあっても、必ず `groups` の処理に入る。
    そこで `grid.rs:859` により `Err(UnrewritableReference)` になる。
- プローブ（`phase1_review_r3.rs` の `book` ヘルパー、`p1_two_masters_with_one_si` の fixture）:
  - 同じシートで `insert_rows(10, 1)` → `Err(UnrewritableReference { "shared formula 0" })`。バイトは入力と同一。
  - 同じ fixture を Sheet2 に置き、Sheet1 で `insert_rows(10, 1)` → 同じく `Err`。
  - 対照（master が 1 つ）→ `Ok`。
- つまり、`Ok` の行 op が R1 に渡す census には、ambiguous なエントリが 1 つもない。「古いエントリから引き継ぐ」は
  正しいが、自明に `false` を引き継ぐだけである。round 4 M1 の「グループが帯にかからなければ `Ok`」という再現は
  誤りだった（レビュー側の誤り）。
- 影響:
  - §7「Ambiguous group」のテストは `Ok` を期待しているが、main では `Err` になる（実装者はここで止まる）。
  - 変異 `AmbiguityLost` は等価変異で、殺せない。
  - §3 の根拠の文（「`plan_formulas` refuses every group it would edit … an ambiguous group it does not edit keeps
    its masters」）は、拒否の範囲を狭く書いている。
- 修正案:
  - §3 の根拠を次のように書き換える。「ambiguous なエントリは `Everything` を読むので、どの行 op も `grid.rs:859` で
    拒否する。`Ok` の op の census に ambiguous なエントリはない」。
  - §7 のテストは、`Err(UnrewritableReference)` と `Err ⇒ byte-identical` を確かめるものにする（同じシートとほかの
    シートの 2 通り）。
  - `AmbiguityLost` は外す。代わりに、`Narrow::Rows` の入口で「ambiguous なエントリがない」を `debug_assert` に
    してもよい。

### m2（Minor）: §3 の「`patches`; keyed by the old position」は今のコードと合わない。位置は `formula_paths` で落ちる

- 根拠:
  - `FormulaEdits` は `(sheet, at)` を鍵に持つ。しかし、`GridPlan::formula_paths`（`grid.rs:599-610`）と
    `formula_paths`（`grid.rs:999`）がそれを取り出し、`patches` には `([di, ri, ci], FormulaEdit)` で入れる。`at` は残らない。
  - さらに、`patches` は closure の中の `for (name, _, features) in patches` で消費され、そのあとで `rebuild_keeping` が呼ばれる
    （`grid.rs:1289-1301`）。
  - R1 が plan の値を使うには、編集中のシートについて `(at, FormulaEdit)`（`formula_cells` の `at`）を、apply の後まで
    残す必要がある。
- S7 は `HashMap<(sheet, at), FEdit>` を前提に測っている。これは、上のように残した形と同じ費用である。
- 修正案: §3 に一文足す。「`formula_paths` が返す組に `at` を持たせ、`patches` を消費する前に、編集中のシートの分を
  `Narrow::Rows` に渡す」。

### m3（Minor）: 1 つの `c` に `f` が 2 つある（schema 違反の）入力で、plan の値と whole load が食い違う

- 根拠（コードの読みによる。プローブは `heavy.sh` の順番待ちで走らせられなかった）:
  - scan は `f` の開始タグごとに `c.f` を上書きする（`census.rs:514-519`）。そのため、census の text と属性は**最後の**
    `f` のものになる。
  - `apply_formulas` は `into_child_by::<sml::CellFormula>(|_| true)`（`grid.rs:973-976`、`lens.rs:653`）で**最初の**
    `f` を書き換える。`GridPlan::validate` は `f` が 2 つあっても拒否しない（`grid.rs:484-485`）。
  - 例: `<c r="B10"><f>A10*2</f><f>A10*3</f></c>` に `insert_rows(5, 1)` をかける。
    - main は最後の `f` の text（`A10*3`）を `A11*3` に訳し、最初の `f` に書く。whole rebuild は最後の `f` を読み直すので、
      census は `A10*3` のままである。
    - R1 は plan の値で `A11*3` にする。`VERIFY_ROW_SHIFT` は panic し、release では census が reopen と食い違う。
  - 元の不整合（最初の `f` に最後の `f` の訳を書く）は main からある。R1 はそれを census の不一致に変える。
    schema 違反の入力に限られ、fuzz や oracle が拾いうる。
- 修正案: §3 のフォールバックに「`f` を 2 つ以上持つ式セルがあるシート」を足す（`validate` の walk で数えられる）。
  または、別の Issue で main の拒否にする。§7 に fixture を 1 つ足す。

## nit

- n1: §3「The strip」の「after the move」に、帯で消える位置を飛ばすことを明記するとよい。
  - `deps.results.retain` は anchor が生き残るかで絞るだけである（`grid.rs:1164-1165`）。
  - そのため、生き残る配列の結果範囲が削除行にかかると、削除される行のセルも `planned.cells` に入る。
  - `band.cell(at)` が `None` なら飛ばす、と書く。

## 重点ごとの所見

1. **plan からの更新と whole rebuild の一致**:
   - 編集中のシートに対する apply の書き込みは、strip（`v`/`is`/`t`）、`apply_formulas`（text・`ref`・`t`/`si`・
     `r1`/`r2`）、`renumber`（`r` のみ）、`remove`（行と、連続する削除行の間の空白）だけである。
     `features.rewrite`/`finish` は `sheetData` に入らない（`features.rs:323`）。`SharedStrings::apply` は sst だけを変える。
   - 共有グループについて確かめたこと:
     - 候補の昇格（text と `ref` が両方入る → `master: true`）。
     - 縮んで detach（`Some(None)` で `ref` を外し、`t`/`si` も外す → `Normal`、`range: None`）。
     - 自分の edit がない member（text は空のまま）。
     - `ref` を持つ member（`Some(None)` の edit が出る）。
     どれも scan の規則と一致する。
   - 配列・動的配列の `ref` は、plan が変えたときだけ edit になる。だから「`range` は動かさない」で正しい。
   - data table の `inputs` は `FCell` に現れない。
   - strip は位置で行う（結果範囲の中の式セルを含む）。`results_stripped` は false、`spill_error` は strip 時に false に
     する（scan と一致）。`has_cache` を上げる書き込みはない。削除行の `vm_cells` を落とす。fid は詰め直す。
   - ほかのシート（strip だけのシート、式が書き換わったシート）は `touched` に入り、scan し直される。Journal の
     `Deferred` は strip しない。`record_strips` は記録だけである。
   - plan の外で census を変える書き込みは見つからなかった。例外は m3（schema 違反の入力）だけである。
   - `SheetIndex` は `sheetData` の root での位置を持たない。そのため、features が root の子を消しても、移した索引は
     ずれない。`RowEntry` の `cells`・`cells_end`・`misordered` は、行の番号に依らない。
2. **`ambiguous_group` の引き継ぎ**: 正しい。ただし、根拠は §3 の文より強い（m1）。`Ok` の行 op の census には、
   ambiguous なエントリがない。削除で master が消える場合も、`next != Some(at)` で同じ拒否に入る。
3. **費用と §9 の守り**:
   - S7 は `FCell` の形を std 型で模し、編集を位置で引く。これは m2 の形で残した plan と同じ仕事量である。
   - 測っていないものは、全シートにわたる `cells` の詰め直しと `vm_cells` の移動である。どちらも O(式の数) の整数・
     `String` の移動で、S3 と S7 の桁から外れない。
   - §9 の受け入れ条件「1 回目・2 回目とも、既定の policy と Journal で main より遅くない」と、守り（閾値で
     `scan_parsed_sheet` に落とすか、whole rebuild に落とす）は、`structural_ops_cost` で検証できる。
4. **テストと変異**:
   - 移動の経路を通る fixture は、名前で指定されている（`=$A$1`、`{=Sheet2!A1:A2}`、`KeepStaleCaches`）。
   - `StripByFid` は、結果範囲の中の、壊れた `ref` の式セルで殺せる。`KindNotDerived` は、昇格と detach で殺せる。
     `VmCellsKept` は、`VERIFY_ROW_SHIFT` の `census_dump`（`vm_cells` を含む）でも殺せる。
   - 殺せないのは `AmbiguityLost` だけである（m1）。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

Minor の 3 件は、どれも本文の数行の修正で済む。実装（R1）の着手を止めるものではない。m1 の §7 のテストを
直さずに着手すると、実装者は `Err` に当たって止まる。そのため、m1 は実装のタスク仕様で必ず渡すこと。
