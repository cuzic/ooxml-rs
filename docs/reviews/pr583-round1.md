# PR #583 レビュー（Opus, round 1）

対象: fix/xlsx-journal-spill-stale-v @ 142cff8d

## 結論（先に）
修正は ADR-0024 R3 の net rule（保存時に Base の `s` と比べる）と、オラクル 1 の述語 `style_seed`
（`rec.style_targets` にあり、最終の style が Base と違う）に Journal 側を合わせたもので、白箱比較やオラクルに例外を足していない。
carried mark の無いセルの挙動は変わらない。新しい種は保存時に `base_s` と比べてから使うので、Base に戻ったセルでは `<v>` を余計に落とさない。
Blocker と Major は無い。converged: yes。

## 確認したこと
- **carried mark の無いセル**: `write_back` は従来どおり `style_seqs.clear()`。`calc_inputs_before` のフィルタは `differs || carried.is_some()` で、
  carried が無ければ `differs` と同じ。`close_epoch` の追加条件は `carried.contains_key` が前提。
  main では「`!differs` で `style_seqs` が空でない」状態は作れなかった（全面復元が常に消す）ので、
  出力が main から変わるのは「carried セルが sensitive な style 書き込みのあとスナップショットに戻った」場合だけ。
  このとき種になるのは最終の style が Base と違うときだけで、述語 `style_seed`（predicates.rs:591）が strip を求める場合と一致する。
  逐次側はその呼び出しの時点で strip しているので、「Journal の strip ⊆ 逐次の strip」も崩れない。
- **逆向きの誤り**: 候補は `StyleSeedCandidate { base: carried.base_s }` を通るので、style が Base に戻ったセル（または等価な XF）は種にならない。
  種の seq は `strip_later` の順序比較にしか使われず、J1 では `cached` が空（debug_assert）。seq の選び方が出力を変える経路は無い。
- **truncate / replay**: truncate の fast path は切ったセルの `style_seqs` を消し、残す op を `accept` で当て直す。
  replay の twin 比較（replay.rs:433）は `carried` と `style_seqs` を比べ、どちらも同じコードを通る。
- **close_epoch の畳み込み**: 戻ったセルで carried を作り直すとき、`content_seq`・`base_formula`・`base_s` は `prev` を引き継ぐので、
  変わるのは `style_seq` だけ。
- **Err ⇒ byte-identical**: 新しい `Err` も拒否も無い。差分に `Instant::now` / `SystemTime::now` は無い。
- **他の PR との干渉**: #581 は `sheet_ops/` と `workbook.rs` で、journal/ の 3 ファイルとは重ならない。

## 手元で回したもの（`--all-features`、`CARGO_BUILD_JOBS=8`、`tools/heavy.sh` 経由、debug ビルド）
- `journal::tests::oracle1::spill`: 3 passed。
- `OOXML_J0_CASES=500 OOXML_J2B_CASES=500 OOXML_J3C_CASES=500` で `journal::tests::oracle1` と `journal::tests::bisim`:
  62 passed、0 failed、3 ignored（20k）。`oracle12_under_reopen`（#585）も 500 ケースでは落ちなかった。
- 手書きの変異（どちらも元に戻した）:

| 変異 | 結果 |
| --- | --- |
| MB: `write_back` の carried 分岐で、残した seq を消し、この呼び出しの seq だけ足す | 落ちる: `..._issue_582` の 2 件と `oracle1_with_chart_sheets` |
| MA: `write_back` の carried 分岐で、この呼び出しの seq を足さない（残すだけ） | **生き残る**（`journal::tests` 702 件が全部通る） |

  PR 本文の 3 つの変異（clear に戻す、`differs` だけ、`close_epoch` の条件）は作者が確かめている。この 3 つは確かめ直していない。

## Findings
### m1（Minor）: carried セルを復元する呼び出し自身が sensitive な style 書き込みの場合（`if style_written && named { push }`）を守るテストが無い
- 根拠: 変異 MA が `journal::tests` を全部通る。この経路は実際に起きうる。
  carried セル（style X ≠ Base）に、新しいエポックで、スナップショットと同じ XF に解決される sensitive な style 書き込みをする
  （例: すでに太字でないセルへの `Font(false)`）。このとき `cur == t.state` で全面復元の分岐に入る。
  push が無いと種にならず、オラクル 1 の述語（`style_targets` に入っていて、style が Base と違う）は strip を求める。
  コードの挙動はおそらく正しいが、確かめるテストが無い。
- 修正案: carried mark のあるセル（style ≠ Base）に、この 1 回の sensitive な style 書き込みだけをして、そのセルを読む式の `<v>` が落ちることを見る固定ケースを `oracle1/spill.rs` に足す。そのケースで MA が落ちることを確かめる。

### n1（nit）: `calc_inputs` のドキュメントコメントが古い
- 根拠: commit.rs の `calc_inputs` の doc に「a style seed needs the cell to still differ」とある。carried セルではもう成り立たない。
- 修正案: 「…carried mark のあるセルを除き」と書き足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
