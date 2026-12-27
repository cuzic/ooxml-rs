# ADR-0038 レビュー（Opus, round 4）

対象: `plan/0038-docxjs-compat` @ `6aa3f9d3`（PR #727, draft 4）

draft 3 → 4 の差分（`git diff 9ec38ab4 6aa3f9d3`）と、同じ head の `crates/ooxml-docx/src/structure.rs`
`insert_section_break`（doc `:391-399`、後半の書き換え `:530-541`）を読んだ。決着した点と owner 決定は蒸し返さない。

## 結論（先に）

**converged: yes**（Blocker 0 / Major 0）。N4 は解消し、§ 4 規則 3 は `insert_section_break` の後半の扱いと
一字一句一致する。m1・m2 も解消。draft 4 の変更（§ 4 規則 3、G12 の dirty フィールドの文、条件 9・12）に
新しい Blocker/Major は無い。Minor 1 と nit 1 は follow-up でよい。

## 前ラウンドの解消状況

- N4（行番号・脚注の振り直し）: **解消**。規則 3 は `pgNumType/@w:start` を落とす、`lnNumType restart="newSection"` を
  `continuous` に書き換えて要素は残す（既定 `newPage` の根拠に §17.6.8）、脚注・文末脚注の `numRestart`/`numStart` は残す、
  の 3 点で、`structure.rs:532-540`（`remove_attr(start)`、`newSection` のときだけ `set_attr(restart, "continuous")`、
  `footnotePr`/`endnotePr` には触れない）と一致する。条件 12 に `lnNumType` と `numRestart="eachSect"` の base が入った。
- m1（dirty 単独の根拠）: **解消**。上流 `table-of-contents.ts:91` のコメントを引き、ADR-0015 §7 が未検証としたことを明記し、
  条件 9 で Word の更新（blank と `load`）を確かめる。ooxml-docx で開き直すと gate される点も書いた。
- m2（組み込み id の一覧）: **解消**（`Caption`・`Bibliography`・`LineNumber` を追加）。

## Findings

### m1（Minor）: 条件 9 で Word が dirty だけのフィールドを更新しなかったときの扱いが書かれていない
- 根拠: 条件 9 は「Word が prompt の後に dirty だけの `TOC` と `PAGEREF` を更新する」を受け入れ条件にしたが、
  ADR-0015 §7 のとおり結果は未知。更新しなかった場合に G12 を `updateFields` 必須に戻すのか、既知の差分として残すのかが無く、
  その時点で ADR の再改訂が要る。挙動は安全側（白紙は上流と同じ出力）。
- 修正案: 「更新しなければ、G12 の結果を ADR-0015 の note に書き、compat 層は `load` の TOC/PAGEREF を `STALE_FIELDS` と
  同じく `features.updateFields` 必須にする」のように分岐を 1 文足す。

### n1（nit）: 規則 3 の脚注の理由は `numRestart` にしか当たらない
- `eachSect` の説明は `numStart` を残す理由にならない（`numRestart="continuous"` の base で後の section の `numStart` を Word が
  どう扱うかは *(u)*）。`insert_section_break` と揃える、が理由として十分なので、そう書けば足りる。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
