# ADR-0039 レビュー（Opus, round 3）

対象: `plan/openpyxl-compat-adr` @ `8e64e34c`（PR #731, draft 3）

## 結論（先に）

round 2 の M1、M2、m1、m3、n1 は解消した。G-R1 はセルごとの `View::resolved_style` を土台にし、`xf` index を出さないので
ADR-0024 F12 に沿う。§2.1 は状態の確認から native 呼び出しが返るまでロックを持つ。
m2 の対応（§5 の touched rows/columns と、`append` の行）には upstream と合わない箇所が 2 つ残る（新 m1、m2）。
どちらも conformance harness の `record()` ログか出力の比較で fail として見つかり、黙って通らない。そのため Minor とする。
**converged: yes**（Blocker 0 / Major 0）。

## 前ラウンドの解消状況

- M1: 解消。G-R1 は `cell_styles(sheet, range)` で、`View::resolved_style`（`journal/view.rs` L391–414）を拡張する。
  `ResolvedStyle` は index を持たず、Base と session の `xf` をどちらもセルごとに解決する
  （`journal/tests/view.rs` L183 の `resolved_style_names_the_parts_and_a_save_numbers_the_session_xf`）。
  G-R5 と §4 の P2 の近道は削除した。本文に G-R5 の名前が残るのは改訂履歴だけ。§3 の日付書き込みも G-R1 を読むので、
  同じセッションで設定した書式も見える。現状の `resolved_style_settled` はグループを 1 つずつ `?` で読むので、
  1 グループでも表せないとセル全体が `Err` になる。グループごとの「not expressible」は拡張の範囲として §7 に書かれている。
- M2: 解消。§2.1 は、セルの読み書き、日付の書き込み、複合操作のどれも、状態の確認、native 呼び出し、状態の更新を
  1 回のロックの中で行う。ファイルライクオブジェクトは `from_bytes`/`to_bytes` を通る（§6）ので、native から Python への
  コールバックは無い。lock order の記述も成り立つ。受け入れ条件 8 に 2 つの競合が加わった。
- m1: 解消。G-W6 は新しい Part A op（値と `StyleRequest::NumFormatOnly`）になった。`NumFormatOnly` は
  `registry/styles.rs` L228 にあり、`CellCall::NumFormat` が `CellOp::StyleOnly` と組み合わせている（`journal/op.rs` L794–797）。
  G-W6 はこれを `CellOp::Number` と組み合わせるだけで済む。受け入れ条件 2 で oracle 1 の対象になる。
- m2: 一部解消。行と列の集合、`values_only` の記録、merge を `max_row` に数えることは入った。ただし新 m1、m2 が残る。
- m3: 解消。構造編集を含むケースでは `data_only=True` の規則を使わない。
- n1: 解消。

## Findings

### m1（Minor）: §3/§5 の「`append` は stored と touched rows の最後の行で、merge を数えない（upstream の `_current_row` と同じ）」は、構造編集と merge の後で upstream と合わない

- 根拠（プローブ、openpyxl 3.1.5。`worksheet.py` L271、L659、L722、L748–750）:
  - upstream の `_current_row` は、セルを作るたびに上がる最大値（L271）で、`insert_rows`/`delete_rows` の後だけ
    `self.max_row` で計算し直す（L722、L748）。`max_row` は `MergedCell` を数える。
    `ws["A1"]=1; ws.merge_cells("A3:D10"); ws.insert_rows(20); ws.append(["x"])` → upstream は A11 に書く。
    draft 3 の規則（merge を数えない）では A2 になる。
  - `insert_cols`/`delete_cols` は `_current_row` を変えない。`ws["A1"]=1; ws["C20"]=5; ws.delete_cols(3); ws.append([2])`
    → upstream の `max_row` は 1 だが、A21 に書く。
  - `merge_cells` は左上のセルを作るので、それだけで `_current_row` が上がる
    （`ws["A1"]=1; ws.merge_cells("A3:D10")` → `_current_row` 3。append は A4）。
    compat の merge が左上に stored セルを作らなければ、draft 3 の規則では A2 になる。
  - §5 の own ケース（`append` after `merge_cells("A1:D10")`）は左上が A1 で既に数えられているので、上のどれも捉えない。
- 修正案: `_current_row` を max_row から導かず、upstream と同じ規則の高水位として sheet proxy に持つ
  （セルの proxy を作るたびと merge の左上で max を取り、`insert_rows`/`delete_rows` の後は `max_row` で計算し直し、
  列の構造編集では変えない）。上の 3 つを own ケースにする。

### m2（Minor）: 行の集合と列の集合を別々に持つと、列を削除した後の `max_row`（行を削除した後の `max_column`）が upstream より大きくなる

- 根拠（プローブ）: `ws["A1"]=1; ws["C20"].value; ws.delete_cols(3)` → upstream の `max_row` は 1（C20 は消える）。
  draft 3 の記録では、列 C は列の集合から消えるが、行 20 は行の集合に残る。そのため `max_row` は 20 になる。
  round 2 の m2（行の削除）と同じ問題が、もう一方の軸で起きる。harness の `record()` ログで fail になる。
- 修正案: 座標の集合（または行ごとの列の集合）で持つ。大きな範囲の `iter_rows` は矩形 1 つとして記録してもよい。
  または、この差を §10 に書いて own ケースにする。

### n1（nit）: 受け入れ条件 2 の「G-R1 keeps mutant 28 failing」は、G-R1 が `style_index` を通らないので、何も確かめない

- mutant 28（`mutant_expose_session_xf`）は `style_index_settled` の中にあり（`journal/view.rs` L379–382）、
  `resolved_style` は通らない。G-R1 についての条件にするなら、「session スタイルのセルで、G-R1 の結果が save の前と後で
  等しい」（`journal/tests/view.rs` L183 と同じ形）と書くほうが意味がある。

## Owner への質問

新しい質問は無い。Q3 と Q4 は owner の判断で、指摘ではない。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
