# PR #525 レビュー（Opus, round 1）

対象: fix/0023-followups @ ad9d0e5c819bb83cf59bb825bcd123e491b91738

## 結論（先に）
#511 の各項目は PR 本文の対応表どおりに入っている。挙動が変わるのは 3 か所（`reads_equal` の `t` 解決、`census_blocked` の削除、binding の `FormulaUnavailable` のシート名）で、`census_blocked` と `SheetArg::label` の削除は挙動を変えない。`reads_equal` は 26 個のプローブで `read_range` の解読と比べ、Excel が書く綴りと、#509 r5 m1 が挙げた綴りでは誤った drop は無かった。誤った drop が出たのは、`<c>` に別名前空間の `v` があるときだけで、これは main から既にある（Minor）。
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）。

## 前ラウンドの解消状況
round 1 のため無し。#511 の各項目:
- #450 r2 m1: `clearing_a_static_array_drops_its_range_from_a_warm_cache` を追加（テストのみ）。
- #450 r2 n1: `census_blocked` を削除。作るのは `census.block` が `None` のときだけ（`scalar_guard_snapshot` は block があると先に `Err` を返す）なので、値は常に false。`validate_scalar_guards` は比較より前に `blocked` で `Err` を返すので、比較は常に `false != false`。キャッシュ経由の `ScalarGuards` も、使うたびに同じ block 検査を通る。挙動は変わらず、ほかに参照箇所も無い。Wasm 側の分岐も無い。
- #509 r5 m1: 下の検証を参照。`t=' str'`、`<v> 1</v>`、`t=' n'`、`t=' b'` は無変更の書き戻しで drop される（新しいテストが通る）。
- #514 r3 m1/n1/n2: テストの強化、`FormulaWithResult(..)` の明示、`cfg` の付与のみ。挙動の変更は無い。
- #518 r2 m1/n1: doc のみ。`truncate` は `JournalBroken` を返すと書き、`JournalBroken` は原因を保持しないと明記した。
- #520 r1 m3: `sheet_label` はロックの中で `sheet_names()` から名前を引く。`SheetArg::label` は削除され、ほかの呼び出し元は無い（grep で確認）。pytest に位置指定と名前指定のアサートを追加。

## #509 r5 m1 の検証（誤った drop を探した結果）
`write_changed_cells` を 1 セル（範囲外）に呼び、書く前後の `read_range` と書いた件数を、PR と origin/main で比べた（プローブはコミットしていない）:

| 入力 | 書き込み | 読み（前） | PR | main |
| --- | --- | --- | --- | --- |
| `t=' b'` `<v>2</v>` | Bool(true) | InvalidValue | 適用 | 適用 |
| `t='b'` `<v>true</v>` | Bool(true) | Bool(true) | drop | 適用 |
| `t=' e'` `<v>#FOO</v>` | Error("#FOO") | Error | InvalidArgument | 同じ |
| `t='e'` `<v> #N/A</v>` | Error("#N/A") | Error(" #N/A") | 適用 | 適用 |
| `t=' n'` `<v>1</v>` | String("1") | Number(1) | 適用 | 適用 |
| `t=' str'` `<v>1</v>` | Number(1) | Text("1") | 適用 | 適用 |
| `<v>1</v>`（数値） | Bool(true) | Number(1) | 適用 | 適用 |
| `t=' b'` `<v>1</v>` | Number(1) | Bool(true) | 適用 | 適用 |
| `t='x'` `<v>1</v>` | Number(1) | InvalidValue | 適用 | 適用 |
| `<v> </v>` | Number(0) | InvalidValue | 適用 | 適用 |
| `t=' e'` / `t=' str'` の型違い | String / Error | 別の型 | 適用 | 適用 |
| `t=' str'` `<v>_x0041_</v>` | String("A") | Text("A") | drop | 適用 |
| `t=' n'` `vm='1'` `<v>1</v>` | Number(1) | Number(1) | drop | RichValueCell |

型が違うとき、読めないとき、空白だけの `v` のときは、PR でも適用される。drop されるのは、`read_range` が同じ値を返すときだけだった。`vm` を持つセルでは、綴りが変わった場合に main の `RichValueCell` 拒否が drop に変わるが、正規の綴り（`t='e' vm='1'`）は main でも drop されるので、それに揃っただけで、データは失われない。
R1（`content_style_same`、`edit.rs`）は差分に無い。Journal の `write_changed_cells` は同じ `plan_changed` を通るので、逐次実行の側と同じ判定になる。

## Findings

### m1（Minor）: 事前 drop の比較値は `state.v`（局所名だけで探した最初の `v`）なのに、`read_range` は `x:v` の QName で読む
- 根拠: `<c r='A1' xmlns:x='urn:x'><x:v>1</x:v><v>2</v></c>` に `Number(1)` を書くと `Ok(0)` になり、セルは 2 のまま読める（誤った drop）。原因は `journal/state.rs` の `child(c, "v")` が `e.name().local() == "v"` で探すこと。これは main から既にある（`t='b'` の同じ形も main で drop される）。この PR では、`t=' b'`（`<x:v>1</x:v><v>0</v>` に `Bool(true)`）と `t=' e'`（`<x:v>#N/A</x:v><v>#REF!</v>` に `Error("#N/A")`）が、main では適用されていたのに drop されるようになった。Excel はこの形を書かないので Minor とした。
- 修正案: 新しく入れた Number/Bool/Error の腕では、比較値を `sml::CellView(lens).cell_value()`（`read_range` の `value()` と同じ取り方）から取る。follow-up でよい。

### m2（Minor）: 新しい `CellOp::Error` の腕を壊す変異が、どのテストでも落ちない
- 根拠: `worksheet.rs` の Error の腕を `return Ok(false && stored == e);` にしても、`--test range_writes`（51 件）と lib の `range_writes`（24 件）がすべて通る。`oddly_spelled_array_result_cells_round_trip_for_free` に error のセルが無い。
- 修正案: 同じテストに `t=' e'` `<v>#N/A</v>` の array 結果セルを 1 つ足す。

### n1（nit）: コメントの「untrimmed `known` match」と「`t` is not trimmed there」が実装と違う
- 根拠: `EnumType::parse`（`ooxml-core/src/schema.rs`）は `trim_xml_ws` してから照合する。`t=' str'` が `Known(String)` になるのはそのためで、コメントは逆のことを書いている。
- 修正案: 「XML 空白を除いた `known` 照合（`read_range` と同じ）」に直す。

### n2（nit）: `t=' inlineStr'` と `t=' s'` は、まだ無変更の書き戻しで drop されない
- 根拠: `state_of` が `t == Some("inlineStr")` と `Some("s")` を文字どおりに比べるので、`String("a")` は（読みは `Text("a")` なのに）適用される。array の範囲の中では `ArrayResultCell` で拒否される。安全側の挙動で、#509 r5 m1 の対象外。
- 修正案: 揃えるなら、同じ follow-up で `state_of` の `t` も `data_type()` で解決する。

## 検証
- `cargo test -p ooxml-xlsx --all-features --test range_writes`: 51 件 ok。
- `cargo test -p ooxml-xlsx --all-features --lib -- scalar range_writes normalized`: 46 件 ok、1 件 ignored。
- 手書きの変異は 1 つ（m2。生き残った）。
- CI はレビュー時点で Rust のジョブが pending、ほかは緑。
- 重なる open PR: #491 も `worksheet.rs` に触れるが、場所は `CellRef` の側（約 239 行）で、`reads_equal` とは重ならない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
