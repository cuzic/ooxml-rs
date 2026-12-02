# PR #257 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1g @ e57492bddcaf2eee15709f7ded6183fa912d49df

## 結論（先に）
round 1 の M1 は直った。`R3SubtractChanged` は revision 8 の B1（style だけ変わった changed セルを strip から除く）を表すようになり、
release build で oracle 1 の cache 述語が落とす。`kills()` は panic の場所でテスト側の assert だけを kill と数える。
m1/m2/n1/n2 も解消、m3 は大部分解消したが、sheet rels の `Relationship` に対する Create 行が Type を絞っておらず、
同じシートの rels への無関係な関係の追加を通す（m1、Minor）。round 1 以降の production の変更は `#[cfg(test)]` とコメントだけ。
converged: yes（Major 0）。

## 前ラウンドの解消状況
- M1: 解消。switch は `seeds` / `written`（seq `u64::MAX`）/ `cached` に入れる。debug と `--release` の両方で
  `mutant_r3_subtract_changed_set_is_killed` は `tests/mod.rs:574` の `Journal side: [cache/deps] cache: Sheet1!C1 keeps a <v> but Sheet1!A1 changed in content` で落ちる
  （release では debug_assert が無いので、oracle だけで kill している）。release の台帳 18 件すべて pass。
  stricter `kills()`: panic hook が最後の panic の file を記録し、`journal/tests/` か `tests/common/` のときだけ kill。
  5 行以上を `--nocapture` で確認: `R3SubtractChanged`（mod.rs:574）、`R1BeforeValidation`（mod.rs:471 refusal 不一致）、
  `R3MissingIsContent`（mod.rs:574）、`SkipGrowsDimension`（mod.rs:574）、`R3HandoffSeeded`（mod.rs:577 strip subset）、
  `RecoveryDropsLastOp`（mod.rs:543 `P differs`）、`FormulaOnly`（mod.rs:574）。どれも src 側の assert ではない。
- m1: 解消。hook は `Pair::journal_hook` で Journal の save の間だけ立ち、panic は `Journal side: [cache/deps] ... G3 keeps a <v> but A2 changed`。
- m2: 解消。skip は `SharedFormulaMaster` の差に限る。`only_group_storage_refusal_differences_are_skipped` が他の kind を拒む。
- m3: 大部分解消（残りは下の m1）。part は種類ごとの名前、wb rels / CT は `Type` / `PartName` / `Extension` で絞られた。
  負のテスト（note op で styles の rel、image op で styles の override、別シートの rels、`xl/drawings/other/`）は旧 `PART_OPS` なら通るもので、今は Err。
- n1: 解消（7 行目に注記）。n2: 解消（`barrier_targets` にコメント）。
- follow-up (b): `RecoveryDropsLastOp` を追加。`rebuild()` 後の `finish_live` で `P differs` が出て kill（oracle の判定）。

## 確認したこと（指摘ではない）
- production の差分: `commit.rs` / `replay.rs` の変更は `#[cfg(test)]` の switch と、`cfg(not(test))` で `false` になる
  debug_assert の条件だけ。`mod.rs` はコメントだけ。非テストの build の挙動は変わっていないので、oracle 1 の 2,000 件は回していない。
- 20k 実行への影響: テスト側の変更（m2 の skip 制限、m3 の許可の絞り込み）は oracle を厳しくする方向で、以前の 20k の pass はもう保証にならない。
  そこで oracle 11（oracle 4 込み）を `OOXML_J1_CASES=20000` の release で回した: pass（185 秒）。
- `cargo test -p ooxml-xlsx --all-features --lib journal`（debug）: 284 passed / 0 failed / 11 ignored。

## Findings

### m1（Minor）: `SHEET_RELS_MAY_APPEAR`（Create、`only: &[]`）が、そのシートの rels へのどの `Relationship` の追加も許す
- 根拠: p4 の Create は「入力の集合 ⊆ 出力の集合」を見るだけで、`only` が空なのでどの Type も選ばれる。コメントは「the part itself, once」だが、
  実際には要素の追加を許している。プローブ（コミットしていない）: `locality_accepts_the_part_writing_ops` の image op の出力の
  `xl/worksheets/_rels/sheet1.xml.rels` に `Type=".../hyperlink"` の `Relationship` を足すと `locality(...)` は `Ok`。
  影響は op のシートの rels に限られ、production のバグがあって初めて見逃しになる。
- 修正案: Create 行にも種類ごとの `Type` を付ける（notes: comments/vmlDrawing、images: drawing、tables: table、threads: threadedComment）。
  rels part ができること自体は Create 行が 1 つでもあれば `rels_may_appear` で許されるので、その判定は別の目印に分ける。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）
