# PR #513 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j3e-c @ 5dd9bb28484a818acd332f780a09ca43224cb5f8（範囲: 5ecfa995 以降の差分と、#515 を取り込んだマージ 24c534d4）

## 結論（先に）
converged: yes。この PR 自身のコミット（c959e111、5dd9bb28）はテストと ADR の note だけを変え、製品コードには触れていない。
`edit.rs`、`worksheet.rs` などの差分は main（#509、#515）から来たもので、24c534d4 の `git show --remerge-diff` は空だった（手書きの衝突解消なし）。
m3 のシート単位の絞り込みは、シート操作が無いケースでは正しく効く。ただ、`structural_sheets` は安定 id ではなく「操作した時点の位置」を記録している。
そのため、シートの削除、追加、移動の後に構造操作が来ると、別のシートの上限検査が飛ばされる（Minor）。ほかに nit が 1 件。

## 前ラウンドの解消状況
- m1: 解消。oracle 14 の 20k 実行は skip の無い head で回し直し、8f04533c での実行は置き換えられたと書いてある。
- m2: 解消。`ledger_j3.rs` に J3e-a の `SaveMutant` を 6 行足した。note の「29 rows, 20 distinct killing tests」は行と一致する。
- m3: ほぼ解消。テストのロジックはシート単位になった（下記 m1 を除く）。oracle 11 の record も `Op::Structural`/`Op::Splice` のシートを入れるようになった。
  以前は `structural_ops` がケース全体のフラグとしてこの節を全シートで止めていたので、新しい形は弱くなっていない。
  `structural_ops` で決まるほかの節（formula text、carry）は変わっていない。oracle 11 はシート操作を生成しないので、位置と id は一致する。
- n1: 解消（`"D4"`。`sheets.rs` と note の両方）。n2: 解消（単独の 20k 実行と、環境変数を記載）。
- #464/#515 の note: 中身は #515 の修正（hand-off の新しい master は style seed ではない）と合っている。seed は `proptest-regressions/journal/tests/oracle1.txt` に入っている。「C6 may proceed」も妥当。

## 検証したこと
- 実行（release、`--all-features`、5dd9bb28、既定の件数）: `journal::tests::oracle1` 32 passed（3 ignored）、`journal::tests::history`（oracle 11）30 passed（3 ignored）。
- 変異 `canonical::grown_dimension` で `grown != range` のとき `grown.last.col += 1` とし、`oracle1/moves.rs` の `book()` に手書きのプローブを足した（どちらもコミットしない）。
  - C: 構造操作は Sd、書き込みは Sc（シート操作なし）。落ちた（`dimension: sheet 2: A1:F9 is larger than … (A1:E9)`）。round 1 ではケース全体で飛ばしていたので、この形は生き残っていた。
  - D: 構造操作と書き込みがどちらも Sd。生き残る。節が飛ばされる想定どおり。
  - B: `del("Sb")` の後、構造操作は Sd（位置 2）、書き込みは Sc（位置 1、安定 id 2）。**生き残る**（下記 m1）。
  - 変異なしではすべて通る。シート操作の後に構造操作が来るケースでも、誤検出は出なかった。
- CI（5dd9bb28）: Rust のジョブ（test、clippy、codegen）は、この文書を書いた時点でまだ pending。ほかのジョブ（libreoffice、python ×2、Node、TS、3 つの read-back）は pass。

## Findings
### m1（Minor）: `structural_sheets` は安定 id ではなく、操作時の位置を記録する
- 根拠: `tests/mod.rs:806` は `self.struct_log.iter().map(|(_, op)| op.sheet)` を入れる。`StructOp.sheet` は、その操作の時点の位置である（`apply_seq` は `worksheet_by_index`、`Model::apply` は `self.sheet_id(op.sheet)` を使う）。
  一方、`p_dimension` の `i` は `out.stable_sheet(position)`、つまり Base の id である。`loosened_sheets` は id で記録されている。
  先にシートを削除、移動、または前の位置に追加すると、両者がずれる。プローブ B では、Sb を削除した後に Sd（位置 2）へ構造操作をした。
  このとき `structural_sheets = {2}` が Sc（id 2）を指してしまい、Sc の上限は検査されず、1 列広げる変異が生き残る。
  逆に Sd（id 3）は検査の対象に入る。今回のプローブでは誤検出は出なかった。`case_s` の `drive` はシート操作と構造操作を混ぜて生成するので、この形は生成されうる。
- 修正案: push の時点で id に直す（`step_structural` の中で、`self.model.apply(&op)` の前に `self.model.sheet_id(op.sheet)` を記録する。`model.apply` はシートの並びを変えないので、後でもよい）。または note を「位置で記録する」と狭める。

### n1（nit）: oracle 11 の 20k 再実行を「24c534d4 で」と書いているが、record の修正は 5dd9bb28
- 根拠: 24c534d4 の `history/across.rs` は `structural_sheets` を設定しない。そのため、そこで回したなら、構造操作のあったシートも含めて全シートで検査したことになる。note の「its record now lists the sheets of the logged structural ops and splices」はその状態と合わない。
- 修正案: 実行した SHA（または「5dd9bb28 の作業ツリー」）を書く。

## 他の PR との干渉
取り込んだ main（#509、#515）の範囲では、衝突も手書きの解消もない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
