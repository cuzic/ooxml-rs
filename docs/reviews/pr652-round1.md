# PR #652 レビュー（Opus, round 1）

対象: fix/xlsx-rename-column-dimension @ a0d1b98e08a64b0fb16ac27b1535a033a2f2a62a

## 結論（先に）
「ライブラリは正しく、oracle 1 が誤り」という結論は正しい。逐次と Journal は、`h1→h3→h1` でどちらも `A1:E8` を書く（プローブで bytes の `dimension` を比べた）。
これは ADR-0024 §4.4 の「R2 は current difference だけを終わらせ、carried mark は残る」と、`journal/tables.rs` の手順（見出しの snapshot、適用、R2、`close_epoch`）のとおりである。
harness の変更は、ライブラリが見出しを判定する時点（op の後、epoch を閉じる前）に oracle の観測をそろえるもので、検出力は上がった。旧 harness は「carried mark を `dimension` に数えない」変異を正しいとして受け入れていたが、新 harness はこれを落とす。
converged: yes。ただし、範囲外で、copy_sheet の複製先に carry が引き継がれない harness の別の穴を見つけた（Issue 化を推奨）。

## 前ラウンドの解消状況
初回（発端は `docs/reviews/pr649-round1.md` の「範囲外の観察」。この PR はその観察にそのまま答えている）。

## 検証

### 1. ライブラリが正しいか
`sales_base`（Base の `dimension` は `A1:C8`、見出しは `E1:F1`）で、逐次の `Workbook` と Journal の save の `<dimension>` を比べた:

| 操作列 | 逐次 | Journal | oracle 1 |
| --- | --- | --- | --- |
| `rename_col h1→h3, h3→h1`（形 1） | `A1:E8` | `A1:E8` | 通る |
| `F1="h9"`, `rename_col h9→h2`（形 2） | `A1:F8` | `A1:C8` | 通る（R2 の write-back は広げない。ADR-0024 §6.1 の許される差） |
| `rename_col h1→h3`, `rename Sales→Sx`, `rename_col h3→h1`（Sx 上） | `A1:E8` | `A1:E8` | 通る |
| `rename_col h2→h5, h5→h2` | `A1:F8` | `A1:F8` | 通る |
| `rename_col h1→h3`, `A9=1`, `rename_col h3→h1` | `A1:E9` | `A1:E9` | 通る |
| `rename Sales→Sx`（G 列の式を書き換え）/ その往復 | `A1:C8` | `A1:C8` | 通る |
| `G3=5`, `rename_col h1→h3`, `G3=7` | `A1:G8` | `A1:G8` | 通る |

形 1 で Journal が広げる理由は、`accept_table` が見出しを target として snapshot し（`tables.rs` L49–56）、R2（L81–84）のあとで `close_epoch`（L86）が `t.differs` の見出しに carried mark を付けるからである（`structural.rs` L203）。
そのあと `changed_by_sheet`（`commit.rs` L619）が、carried mark のあるセルで `dimension` を広げる。ADR-0024 §4.4 の最後の文（「carried mark stays … keeps growing `dimension`」）どおりで、oracle を緩めてライブラリの誤りを隠しているわけではない。

### 2. harness の変更の検出力
- 見出しは、epoch の始めから op の後までで比べる。ライブラリが判定する時点（R2 の後、`close_epoch` の時点）の状態と一致する。見出しを op の前の観測から外しても、失う情報は無い。op の後の観測が、同じ epoch での以前の書き込みを含めて、最終状態で判定するからである。
  no-op の改名は log に残らず、この分岐を通らない。拒否は `Err` の腕に行く。どちらも観測しない。
- 上限の側も強くなった。形 2 で Journal が誤って見出しを carry すると、新 harness は「Base の `dimension` のまま」を求めて落とす。旧 harness は F1（`h9`≠`h2`）を must に入れるので、その誤りを要求していた。
- **同じ盲点がほかの epoch を閉じる op にあるか**: 名前の op と `set_autofilter` はセルを書かない。`rename_table` と `rename_sheet` は式のテキストを書き換えるが、逐次も Journal も `dimension` を広げない（上の表の `rename Sales→Sx`。式は G 列で、`A1:C8` の外にある）。
  Journal が誤って広げた場合は、「no cell differs ⇒ Base の `dimension`」の枝で捕まる。見出しのように、op 自身が書いて carry するセルは、`rename_table_column` の見出しだけである。
- `copy_sheet`: 下の「範囲外の観察」を参照。この PR の差分とは関係なく、main にもある穴。

### 3. 手書き変異（ライブラリ側。プローブも含めてコミットしていない）
- L1: `changed_by_sheet` で carried mark を数えない（`commit.rs` L619 の `self.carried.keys()` に `.filter(|_| false)` を付ける）。
  → `a_string_header_renamed_back_keeps_its_carried_dimension` が `dimension: sheet 0: A1:C8 is outside carry bounds A1:E8 through A1:E8` で落ちる（**殺された**）。
  旧 harness は形 1 で `A1:C8` を要求していたので、この変異を正しいとしていた。
- L2: 見出しの R2 を飛ばす（`tables.rs` L82 の `for &at in &targets` を空にする）。
  → 固定ケースが落ちる（**殺された**）。形 1 では Journal が `A1:C8`、形 2 では `A1:F8` になり、どちらも oracle 1 の `dimension` 述語が捕まえる。
- 既存の switch `HeaderNotTarget` を形 1 に当てた: oracle 1 は落ちる（**殺された**）。ただし、落ちるのは `dimension` 述語ではなく、`finish_live` の live 対 replay の比較である。

## Findings
なし（Blocker / Major / Minor / nit とも 0）。

## 範囲外の観察（Issue を推奨。この PR の差分の外）
**oracle 1 の `DimensionCarries` が、`copy_sheet` の複製先に carry を引き継がない。**
`[E2=9, rename_table Sales→Sx, E2=3, copy_sheet(0 → "C", position 2)]` で oracle 1 が Journal 側で落ちる:
`dimension: sheet 1001: no cell differs, yet Some("A1:E8") is not the Base's Some("A1:C8")`。
逐次も Journal も、複製先の `dimension` は `A1:E8` で同じ（元のシートの `dimension` を写す）。ライブラリは正しい。
`Pair::step` の copy の処理は、`seq_rec.targets` と `copy_targets` を複製先の id に写すが、`dimension_carries` の must/may は写さない。
見出しを使わない操作列でも再現する（`[E2=9, rename Sales→Sx, E2=3]` だけなら通る）。この PR の形 1 の後に copy を置いた場合（`[rename_col h1→h3, h3→h1, copy]`）も、同じ理由で落ちる。
#651（copy_sheet の速度）はこの部分に触れていない。修正案: copy の処理で、元のシートの `dimension_carries` を複製先の id に写す（`moved` と同じ写像）。そのうえで、上の操作列を固定ケースにする。

## 他の open PR との干渉
#651 は `docs/adr/0031-xlsx-journal-more-ops.md` に触れるが、この PR が足すのは R の note で、#651 が足すのは C2 の note である。`git merge-tree` で衝突は無かった。

## CI（読んだだけ）
@ a0d1b98e の時点では、9 件が成功し、4 件が実行中だった。実行中は `test, clippy, codegen --check`、Python binding（ubuntu・windows）、libreoffice。マージの前に全緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）
