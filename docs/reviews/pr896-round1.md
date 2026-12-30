# PR #896 レビュー（Opus, round 1）

対象: impl/xlsx-893-one-cell-anchor-move @ 58a4a4834d99db422401ae2667cdbb4c6e6c16b5

## 結論（先に）
ADR-0018 §3.6.3 のとおり、`xdr:oneCellAnchor` と直下の `twoCellAnchor editAs="oneCell"` の開始位置はセルの規則に従って動く。二セル形では `to` も同じ量だけ動き、`xdr:ext` は変わらない。
開始位置が削除範囲に入った `oneCellAnchor` は、最初に残る行・列のオフセット 0 に移る。残した拒否はどれも byte-identical で、変更は anchor の marker の文字だけに限られる。
Journal も同じ `Planner::drawing_anchors` を通る。converged: yes。

## 前ラウンドの解消状況
初回のため無し。

## 確かめたこと
- **§3.6.3 との対応**: 開始位置が編集位置以降の場合は `from` も `to` も `band.after` で同じ量だけずれるので、サイズはセル数でも EMU でも保たれる。開始位置が編集位置より前の場合は `from` が動かないので、§3.6.3 の「`to` は同じ量だけ動く」は 0 になる。span の内側に挿入しても `to` を据え置くのは規則どおりで、PR 前からの挙動でもある（`phase7_rows_cols::absolute_and_one_cell_drawing_modes_keep_their_position`）。プローブ P4 で列方向も Ok かつ無変更を確認した。
- **開始位置の削除**: `oneCellAnchor` で行・列の両方を確認した。オフセットが 0 の場合（P10）は書き換えない。シート末尾の帯を消した場合（P11）は `band.at` に移る。二セル形の行削除は従来どおり P7b の高さの規則に進み、高さが無ければ `StructureBlocked` を返して無変更（P8）。二セル形の列削除は拒否する。§3.6.3 は移動と書いているが、列幅が要るための安全側の拒否で、note に記録がある。
- **`to` だけが削除範囲に入る場合**: 列（P3）は Ok で何も動かない。§3.6.3 の「only `to` is in the band, nothing moves」と一致する。
- **Err ⇒ byte-identical**: 共有 drawing（P1）、`mc:AlternateContent` で包んだもの（P2）、`rowOff` が無い marker（P5）、同じ part にある別の anchor の `ObjectInDeletedRange`（P7、one-cell の移動と同時）、`ShiftOffSheet`（PR のテスト）は、どれも `to_bytes()` が入力と一致する。
- **局所性**: `move_marker` が書き換えるのは `col`/`row` とオフセットの本文だけ。`assert_l1_except` で DATA と DRAWING 以外の part は変わらず、drawing の比較でもコメントや `&amp;` が保たれている。
- **`editAs` の空白**: `' oneCell '` は trim されて one-cell として動く（P6）。従来の `mode` の扱いと揃っている。
- **Journal**: `Journal::insert_rows` から `structural` を経て同じ planner に入る。journal 側に one-cell 用の別の拒否は無い（grep で確認）。
- **変異**: 手書きの変異で「開始位置が編集位置以降」の条件（`from.index >= band.at`）を外すと `one_cell_end_only_does_not_need_heights` が落ちる。PR 本文の変異 3 件と合わせて、主要な分岐はテストで押さえられている。
- **CI**: 確認した時点で Python (ubuntu)、XLSX package・browser・types、openpyxl read-back は緑。Rust の test/clippy/codegen、Python (windows)、chunked readers、LibreOffice はまだ実行中。
- **他の PR**: `features.rs`、`phase7_drawing_grid.rs`、ADR-0018 に触る open PR は無い。#891（M3 IM）の c108 と ADR-0039 § 10 は、この PR の後で「native は動かす」に書き直すことになる（PR 本文に記載がある）。

## Findings
### m1（Minor）: span の内側の挿入では「サイズを保つ」がセル数の意味にしかならない
- 根拠: `editAs="oneCell"` で `from` < 挿入位置 ≤ `to` のとき、`to` は同じ行・列番号に残る。挿入した行の高さが押し出された行と違えば、表示上の大きさが変わる。§3.6.3 の文言どおりで、PR 前からの挙動でもある。ただし括弧書きの「(size kept)」と、post-acceptance note の「does not recompute `to`」だけでは、この差が読み取れない。
- 修正案: note に「span の内側の編集では、サイズは行・列の数で保つ（EMU では保たない。Excel は保つ）」の一文を足すか、follow-up に回す。

### m2（Minor）: Journal のテストは `insert_rows` だけ
- 根拠: `journal_insert_rows_moves_one_cell_anchors` だけで、Journal 経由の削除（開始位置の削除を含む）と列の編集は確かめていない。共有コードなので危険は小さい。
- 修正案: `delete_cols` で開始位置を削除する場合を 1 件足す。

### n1（nit）: 条件 `from.shifted.is_none() && single || from.index >= band.at && from.shifted.is_some()`
- `&&`/`||` の優先順位に頼っている。括弧を付けるか、名前を付けた bool に分けると読みやすい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
