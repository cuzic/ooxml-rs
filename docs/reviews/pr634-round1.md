# PR #634 レビュー（Opus, round 1）

対象: impl/xlsx-journal-table-rename @ 812581e0b01ef5af02d9a4569af7ad69cea0ba3e

## 結論（先に）

Blocker と Major は見つからなかった。2 つの rename は入口で記録を消し、成功したときだけ `invalidate` の結果を記録する。
Journal はその記録を seq で保存し、書き直した式の echo と見出しセルの echo（B2）を終わらせて、epoch を閉じる。
見出しが Sheet2 にある表、共有文字列 part が無いブック、別シートの依存式、`INDIRECT` の strip を含むプローブで、
oracle 1・replay・`Workbook` の既定出力（narrow と whole で同じバイト）がすべて一致した。
指摘は Minor 1 件と nit 2 件。Minor は、見出しの target のシートを取り違える変異がどのテストにも落とされないこと。
**converged: yes**。

## 前ラウンドの解消状況

PR の初回レビュー。ADR round 1 の指摘のうち、R に関わるものは次のとおり。

- B2（見出しセルの echo）: 解消。`accept_table` が呼び出しの前後で見出しの状態を比べ、変わっていれば echo を終わらせる。
  固定ケース `round_1_b2_the_header_echo_ends` に加え、見出しを Sheet2 の `D1` に置いた同じ形もプローブで確かめた
  （echo は終わり、oracle 1 も通る）。
- m5（見出しを呼び出しの前に特定する方法）: 解消。`table_header_target` は、呼び出しと同じ `table_for_rename`・
  `column_by_name`・`header_cell` を使う。
- n1（入口で `structural_calc` を消す）: 解消。両方の rename の先頭にあり、`a_refused_rename_leaves_no_record` が確かめている。

## 確かめたこと（プローブはコミットしていない）

- **古い値を返す経路（重点 1）**: 次の 4 つの ops 列を、`check`（oracle 1 の `finish_live` と保存の outcome 1）と
  `replays`（shadow のバイト、`calcs`、epoch、`carried`）にかけた。ブックは、表 `Sales` を Sheet2 の `C1:D3` に置き、
  Sheet1 に `G1 = Sheet2!C1&"y"`、`G2 = Sales[[#Headers],[h1]]&"x"`、`G3 = ROWS(INDIRECT("Sales[h1]"))` をキャッシュ付きで置いたもの。
  - `[A8=5, rename_col(h1→h3)]`
  - `[A1="q", rename_col(h1→h3), G1 に同じ式を書き戻す]`
  - `[rename_col(h1→新しい文字列), A8=5]`
  - `[rename(Sales→Revenue), rename_col(Revenue, h2→H2), A8=1]`

  どれも通った。Sheet2 の見出し `C1` は content mark 付きで carried になり、別シートの依存式 `G1` のキャッシュは逐次側と同じく消える。
  `C1` 以外の列（`h2`）の rename では `G1` がキャッシュを保つ（逐次側と同じ）。
  - 保存前の `read_range` のマスクは、PR の `a_table_rename_strips_an_indirect_cache_through_its_record` で確認済み。
  - 記録の読み手は Journal だけ（`take_structural_calc` の呼び出し元は `journal/` の中だけ）。
    `Journal` は table op のあと必ず記録を取るので、ほかの op の `take_structural_calc`（`accept_barrier` の #602 の経路など）に、
    取り残された記録が流れ込むことはない。
- **truncate・replay・recover**: PR の固定ケースは、全カット点・fault 6 段階・twin 一致を見ていて十分。
  上のプローブでも、Sheet2 の見出しを含む列で replay は一致した。
- **製品の変更（重点 2）**:
  - `KeepStaleCaches` と `StripDependentCaches` のそれぞれで、`rename_table_column` → `rename_table` → 文字列の書き込みを、
    `NARROW_OFF`（whole rebuild）と narrow で流した。戻り値（`RewrittenLocation` の列）と `to_bytes` は一致した。
  - テンプレートから作り、共有文字列 part を外したブック（見出しは inline 文字列）でも、列 rename の後で見出しが新しい名前を読み、
    oracle 1 と replay が通った。
  - `column_by_name` と `header_cell` への切り出しで、エラーの種類と順序（重複した old → 未知の列 → 重複した new → 範囲外）は変わっていない。
  - `touched` については、どのプローブでも、見出しのシート、書き直した式のシート、`invalidate` が strip したシート、
    表 part が `change.docs` に入っていた。`verify_narrow` は全テストで走っていて、census・index・context の食い違いを落とす。
- **`accept_barrier` からの切り出し（重点 3）**: `echoed_states`・`end_changed_echoes`・`target_snapshots` は、元のループと同じ順序で
  同じ値を返す。snapshot が 1 つ取れないと、元のコードは `fresh.clear(); snapshot_ok = false` にしていた。新しいコードは `None` を返し、
  呼び出し側が `(Vec::new(), false)` にする。同じ結果。
- **生成器のケース数（重点 4）**: debug ビルド、`--test-threads=1`、負荷平均 5.3 で計った。
  - `the_structural_generator_accepts_and_refuses_structural_ops`（150 ケース）: 14 s
  - `the_structural_generator_draws_name_ops`（160 ケース）: 44 s
  - 新しい `the_structural_generator_draws_table_renames`（256 ケース）: 73 s

  CI ではほかのテストと並列に走り、test ジョブの時間は増えていない（下の「CI」）。150 と 160 への引き上げは、表の op が
  構造 op の枠を分けたことで床を保つためで、妥当。
- **計測（重点 5）**: 「before」は main ではなく、この PR に `OOXML_NARROW_OFF=1` を付けたもの。差は rebuild の経路だけなので、
  比べ方は妥当。差は約 390 ms と 415 ms で、残りの大半が閉じた世界の走査（S3）だという読みとも合う。ただし中央値だけで、
  ばらつきは書かれていない（n2）。列 rename の後の文字列書き込みが 480 ms かかるのは、見出しの書き込み経路
  （`apply_writes_with_insertion`）が registry を捨てるため。main と同じで、この PR の退行ではない。

## 手書き変異（PR とは別に）

| 変異 | 内容 | 結果 |
|---|---|---|
| A | `accept_table` が見出しの target のシートを常に 0 にする（`(s, at)` → `(0, at)`） | **生き残る**（lib 1307 件すべて通過）→ m1。上の Sheet2 のプローブでは落ちる（B2 の形で echo が終わらない。oracle 1 の形では `registry/strings.rs:716` の assert） |
| B | `target_snapshots` が、すでに追跡中のセルも snapshot し直す（`self.tracked.contains_key` を見ない） | 落ちる: `journal::tests::commit` の `m4_a_later_clean_node_written_and_back_keeps_the_first_output` ほか多数（barrier と共有の経路） |
| C | 見出しの書き込み経路で、見出しのシートの part を `narrow_touched` から外す | 落ちる: `verify_narrow`（`workbook.rs:630`）で `a_column_rename_carries_its_header_and_closes_the_epoch`、`the_product_change_keeps_the_default_output` ほか |

PR の「共有文字列の guard は殺せない」は、guard が冗長だから。理由は PR 本文の説明とは違う（n1）。

## Findings

### m1（Minor）: 見出しの target のシートを取り違えても、どのテストも落ちない

- 根拠: 固定ケースの見出しはすべて `Sales`（Sheet1 = 位置 0）にある。生成器の `Tq0` も Sheet1 の `J1:K3` にある。
  Sheet2 の表 `Bare` には見出し行が無い。そのため、`accept_table` が target のシートを常に 0 にする変異 A は、lib の 1307 件をすべて通る。
  この変異は、Sheet2 の見出しの代わりに Sheet1 の同じ番地を snapshot し、R2 にかける。本物の見出しには carried mark も付かず、
  echo も終わらない（B2 の穴が Sheet2 以降で開き直る）。実装は正しく、Sheet2 のプローブは通る。
- 修正案: 見出しのある表を Sheet2 に置いた固定ケース（B2 の形と、carried mark の assert）を足し、変異 A が落ちることを確かめる。
  生成器の `TableG::adding` が、ときどき Sheet2 に表を置くようにしてもよい。

### n1（nit）: 共有文字列 part を `narrow_touched` に入れる行は冗長で、PR 本文が書く理由は違う

- 根拠: どのプローブでも、共有文字列 part は `change.docs` にも `change.bytes` にも入っていなかった
  （`sst_in_docs=false` を一時的な出力で確かめた）。PR 本文は「この場合はすでに stage されている」と書くが、そうではない。
  変異が生き残る本当の理由は、`StringRegistry::apply`（`registry/strings.rs:311`）が追加した項目を `wb.shared_strings` に push し、
  キャッシュが新しい part と同じに保たれること。そのため `keep_sst` で残しても、`verify_narrow` のキャッシュ比較は通る。
  この行があると `load_shared_strings` で項目を読み直すので、少し遅くなる。
- 修正案: 本文と ADR の note の理由を直す。行は「念のため」と書いて残すか、外して読み直しを省く。

### n2（nit）: 計測にばらつきが書かれていない

- 中央値 3 回と負荷平均だけが書かれている。負荷平均 5 前後の共有マシンで 18〜20% の差なので、3 回の最小と最大も書くとよい。

## 範囲外の観察（この PR の指摘ではない）

- 見出しセルが式（`<c r="E1" t="str"><f>"h"&amp;"1"</f><v>h1</v></c>`）で、calcChain に `E1` があるブックで
  `rename_table_column("Sales", "h1", "h3")` を呼ぶと、見出しは文字列 `h3` になる。しかし calcChain には `<c r="E1"/>` が残る。
  oracle 1 は逐次側で「calcChain: kept although the formula-cell set changed」と落ちる。式でないセルを指す calcChain は、
  Excel の修復対象になる。calcChain の扱いは書き込みの plan（`plan_writes_after`）で決まり、PR はそこを変えていない。
  rebuild の種類にもよらない（calcChain に `E1` が無い形で、`NARROW_OFF` でも出力が同じことを確かめた）。この PR の前からある問題。
  ふつうの `set_string` で式のセル `B1` を上書きした場合は、oracle 1 が通る。
  Excel が書くファイルでは見出しが式になることはまず無いので、優先度は低い。直すなら別の Issue にする。
- 列 rename の見出しの書き込み経路では、文字列 registry を捨てている。書き込みの直後の registry は新しい package と同じなので、
  `rename_table` と同じように `Keep` で残せば、次の文字列書き込みの 480 ms を省ける見込みがある。follow-up の候補。

## CI

head 812581e0 の CI はすべて緑（`test, clippy, codegen --check (Rust 1.99)` は 39 分 19 秒、Python binding、python-pptx、
openpyxl、LibreOffice ほか）。test ジョブの時間は、最近の main や T（#631）の run（35〜40 分）と同じ程度で、生成器のケース数を
増やした影響は CI では見えない。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）
