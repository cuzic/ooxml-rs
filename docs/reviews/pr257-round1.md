# PR #257 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1g @ 911a6079294043b3ad86f37059f0ecba2a22e28c

## 結論（先に）
production の 2 つの修正（`barrier_targets` の hand-off 新 master、`calc_strip_deps` の空 content walk）は
ADR §4.4 / §7.1 R3（C3a/C3b: style seed は自セルを strip しない）と sequential に一致し、どちらも外すと落ちるテストがある。
net style seed への述語変更は R3 より弱くない。ただし台帳の「caught」には看板の B1 で穴がある:
`R3SubtractChanged` は oracle ではなく内部の `debug_assert` で落ちており、B1 を表していない（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
（round 1。なし）

## 確認したこと（指摘ではない）
- 既定件数: `cargo test -p ooxml-xlsx --all-features --lib journal` 282 passed / 0 failed / 11 ignored。
- 修正 (b): `if content.is_empty()` を外すと `a_style_write_on_a_style_reading_formula_keeps_its_cache` が `p_strip_subset` で落ちる。
  空 walk が返すのは `Everything` だけで、style seed ごとの walk も `Everything` を返す（自セルは除く）。なので削れるのは
  style seed 自身のセルだけ。content seed があれば content walk が `E1` を返し、sequential の content write も `E1` を strip するので一致する。
  3 つの呼び出し元（`finish_calc` / `pending_strips` / `would_strip`）は同じ `calc_strip_deps` を通るので、C3b の共有 plan は保たれる。
- 修正 (a): `NoHandOffTargets`（早期 return で、修正を外すのと同じ）は
  `a_barrier_write_over_a_hand_off_master_tracks_the_new_master` で落ちる。superset にしたことで、変わらない member は
  `cur == t.state` で自分自身に戻る。`named: true` が効くのは P が Base と違うときの seq だけで、seq を読むのは cached セルだけ
  （J1 では空、`calc_inputs` の debug_assert で確認）。
- net style seed: `net_style` は sequential 側の有効 `xf` を Base と比べる独立の計算で、Journal の記録を写したものではない。
  変わったまま残る sensitive な style write は残るので、R3 が要求する strip は求め続けている。外れるのは Base の index に戻ったセルだけ。
- 台帳のスポットチェック（panic の理由を出して確認）:
  `NoR1`（白箱 assert）、`R1BeforeValidation`（refusal 不一致 `MergedCell` vs `Ok`）、`R3MissingIsContent`（`fullCalcOnLoad` 述語）、
  `R1MissingAsNoop`（P の差）、`SkipGrowsDimension`（dimension 述語）はどれも名前の挙がったテストで、主張どおりの理由で落ちる。
- `R1SkipGroup` が equivalent であること: group セルへの書き込みはどれも node を変える（`<f t="shared" si>` → `<f>text</f>`、
  array anchor は `t="array"` が落ちる）ので、`node_same` が (b) を含んでしまう。master を自分の式で書き直した後の
  `merge_clearing("C2:D2")` / `("D3:E3")` でも区別できなかった。主張を認める。
- 延期した項目（dead id、structural、`truncate_fast`、C6）は J2–J4/C6 の機能が要るもので、妥当。
- follow-up: oracle 4 の part-writing ops は、20k 実行で `NoHandOffTargets` 相当の Journal バグを実際に捕まえている。
  View の dimension と save の照合は、View だけの変異（`dimension_settled` で `changed_by_sheet(true)`）を 2,000 件で捕まえ、
  固定ケース 2 本でも捕まえる。fault 後の save（`finish_live`）については、試した変異（replay で `tracked` を clear しない）が
  既定件数の oracle 1 を通った。ただしこの変異は replay が同じ snapshot を作り直すのでほぼ等価で、穴の証拠にはならない。
  確かめられたのは、PR のテスト（op を Journal 側にだけ流す）が落ちることまで。

## Findings

### M1（Major）: 台帳 12 行目（B1, `R3SubtractChanged`）が oracle で捕まっていない。switch が B1 を表していない
- 根拠: switch は `calc_inputs` で `out.written` にだけ push し、`out.seeds` には入れない。そのため
  `calc_strip_deps` の `debug_assert!(written keys == seeds)` が panic し、`kills()` はこれを kill として数える。
  この debug_assert を外すと `mutant_r3_subtract_changed_set_is_killed` は「R3SubtractChanged survives」で落ちる。
  release（20k 実行の構成）では生き残るということ。そもそも J1 の `written` は `others`（`fullCalcOnLoad`）と
  strip_later の seq にしか効かず、strip から何も引かないので、「changed set を strip から引く」変異になっていない。
  B1 を忠実に作ると（style だけ変わったセルを strip の除外に入れる。手元では `cached`/`written`/`seeds` に seq `u64::MAX` で入れた）、
  同じシナリオ（`A1` 5、`set_font(C1)`）が完全な cache 述語で落ちる（`cache: Sheet1!C1 keeps a <v> but Sheet1!A1 changed in content`）。
  したがって挙動は正しい。間違っているのは、Delivery 1 の受け入れ条件「every rule's mutant caught」の看板である B1 の記録。
  `kills()` / `kills_hook()` が理由を問わずどの panic も kill と数えるので、ほかの行でも同じことが起こりうる。
- 修正案: `R3SubtractChanged` を「style のみ変わった changed セルを strip の除外集合に入れる」に作り直す。
  `kills` は期待する述語の文言（例 `[cache/deps]`）を panic メッセージで照合し、内部の debug_assert による panic を kill と数えないようにする。

### m1（Minor）: `Hook::FormulaOnly` は sequential 側（参照）も変異させ、kill は sequential 側の述語から出ている
- 根拠: hook は共有の `edit.rs` の strip 計画にあるスレッドローカル。`mutant_r3_formula_only_is_killed` の panic は
  `sequential side: [cache/deps] cache: Sheet1!G3 keeps a <v> but Sheet1!A2 changed`。Journal 側だけで見ても
  `saved(group, [A2=99])` は hook ありで `G3` に `<v>4</v>` を残す（hook なしでは消える）ので、捕まえられるはずではある。
  `C7KeepsS0` / `NoSstReset` / `KeepDirty` / `NoDerived` は Journal の経路にしかないので問題ない。
- 修正案: このテストは Journal の save だけを判定する（`saved` + cache 述語）か、hook を Journal から呼ぶ経路に限る。

### m2（Minor）: oracle 11 の variant 4 は refusal がどう違っても skip する
- 根拠: `run_plan` は `!strict && fo.f_results != lo.f_results` なら、誤りの種類を見ずに `skipped: 1` を返す。
  既知の差（group の保存形に依存する `SharedFormulaMaster` など）以外の、Journal 自身の refusal のバグも隠れる。上限は `skipped < 20` だけ。
- 修正案: skip を group の保存形に依存する error kind に限る。または、L を sequential workbook に直接流して同じ refusal になることを確かめてから skip する。

### m3（Minor）: oracle 4 の part-writing の許可が名前の prefix 単位で、全体に効く
- 根拠: notes の op が 1 つでもあると、どのシートのものでも `xl/drawings/` `xl/comments*` は判定されず、
  `xl/_rels/workbook.xml.rels` のどの `Relationship` も変わってよく、`[Content_Types].xml` のどの `Override` も変わってよい。
  別シートの drawing やワークブックの関係（styles/sst など）を壊しても oracle 4 は通す。今の fixture に別シートの drawing は無いので、実害はまだない。
- 修正案: 許可を、op のシートの rels から辿れる part と、その op が足した関係 id に限る。

### n1（nit）: oracle 9 の「`dimension` grown … by the shadow's writes (C5)」に対応する台帳の行が無い
- 7 行目（restored）と 6 行目（skipped）で覆われていると思われるので、そう書くか行を足す。

### n2（nit）: barrier の targets は group member 全員を `named: true` にする
- keyed の hand-off（新 master は unnamed で、自分の seq を保つ）と、P が Base と違う member の seq の扱いが違う。
  J1 では cached セルが無いので見えないが、J2 で cache を持つ書き込みが入る前にコメントで残す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）
