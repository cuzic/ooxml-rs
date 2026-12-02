# PR #266 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2d @ 239d094fd70a6d9ecf1b54136baf4733a3942b07

## 結論（先に）
splice は §8.2 Q2 (A) の「delete → insert → 値の write_cells」を 1 つの `seq` で行い、
途中の拒否は `recover`（commit mark からの replay）で取り消されている。ログ・キー索引・`seq`・ベクタ・
tombstone・echo の終了・スナップショット・shadow のバイトは呼び出し前と同じで、id カウンタは増えるだけだった。
echo の終了（id の死、構造操作による式テキストの書き換え）と、エポックをまたぐ oracle 11 の分類も実態どおり。
Blocker と Major は無い。Minor 2 件（splice の書き換え判定がサブステップごとで、設計判断 (2) と違う／
2 番目以降のサブステップでの fault が PR のテストで通っていない）は follow-up でよい。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 検証したこと（プローブはコミットしていない）
- ベースライン: `cargo test -p ooxml-xlsx --all-features --lib journal` 333 passed / 0 failed。
- **sequential との等価性**: PR の生成器 `g_s`（行・列の insert/delete、splice、式、別シートの式）で 400 ケース・
  2,768 op。各 op の後で、Journal の shadow と `apply_seq` による逐次のワークブック（拒否されたらバイトから戻す）の
  P が一致した。拒否の有無も 57 件すべて一致。各ケースの最後の `rebuild` で shadow のバイトは同一、
  save の P も逐次の結果と一致した。
- **途中拒否の後の save**: save → keyed op → 途中で拒否される splice（insert で `ShiftOffSheet`、範囲外の書き込み、
  重複セル）。`fp`（log、next_seq、keys、echo ends、raw inputs、snapshots、vectors、epoch、carried、
  dead_fx_changed、sheet parts）は変わらず、save は拒否を見なかった twin と同じバイトだった。
- **2 番目のサブステップでの fault と panic**: delete を適用した後で、insert の `StructuralRebuild`・
  `StructuralReindex` と、write の `Target`・`LaterTarget` に fault を注入した（`accept_splice` に一時的なフックを
  入れた）。どれも `Internal` が返り、broken にならず、`fp` と twin の状態は変わらず、カウンタは減らなかった。
  再試行は seq 4 を得て、save は twin と同じバイト。panic（`StructuralRebuild`、`Target`）でも `settle` の後は同じ結果。
- **echo の復活**: A5 に書き、splice で行 5 を delete、同じ位置に insert。新しいセルのキーは別の id で echo は無く、
  死んだキーの echo も `rebuild` の後まで復活しない。
- **style グループごと**: `FormulaWithFormat("B5*2", …)` の後に行を insert すると、Content の echo は終わり、
  6 つの Style キーの echo は残る（§6.1 のとおり）。
- **oracle 11 の分類**: closed と spanning は、noise の change 時と write-back 時の `epoch` を比べて決めている。
  epoch が進むのは構造操作が受理されたときだけで、途中拒否された splice は replay によって epoch が元に戻る。
  spanning なブロックは実際に構造操作をまたいでいる。byte-identical の判定（`spanning == 0`）は、どのブロックも
  1 つのエポック内にあるケースにだけ使われていて、ADR の oracle 11「Across structural ops」と合っている。
- **他の open PR との干渉**: #263/#264 は ADR-0024 の post-acceptance notes だけが重なる（文書上の衝突）。

## Findings

### m1（Minor）: splice での「式の書き換え」がサブステップごとに判定されている（設計判断 (2) は splice 全体の結果で判定）
- 根拠: `structural.rs` の `accept_structural` は、ステップごとに `formula_echo_texts` → 適用 → `end_rewritten_echoes`
  を行う。`splice(Row, 1, 1, [[]])`（行 2 を delete して行 2 に insert）では `E1 = B5*2` のテキストが最終的に
  変わらないのに、echo が終わる（プローブで、テキストは `Some("B5*2")`、`echo_seq` は `None`）。ADR の note J2d (c)
  も「the first step で終わる」と書いている。View law のテストにも、この挙動を許す抜け道がある
  （`(false, None) if delete_and_insert && w.text.is_some()`）。
- 修正案: splice では、最初のステップの前に `formula_echo_texts` を 1 回だけ取り、最後の構造ステップの後に
  `end_rewritten_echoes` を 1 回だけ呼ぶ（id の死による終了はステップごとのままでよい）。合わせて ADR note (c) と
  View law テストの抜け道を直し、delete と insert が打ち消し合う splice で echo が残ることを確かめるテストと変異を足す。
  今の挙動は echo を早めに終わらせて normalized の読みに落とすだけなので、安全側に倒れている。

### m2（Minor）: 2 番目以降の構造サブステップで起きる fault を PR のテストが通っていない
- 根拠: `tests/splice.rs` の `a_fault_in_a_splice_is_undone_by_replay` には「the delete's, then the insert's」と
  書かれているが、`inject_apply_failure` は最初に一致したステップで 1 回だけ発火する
  （`fault = Some((step, false))`）。そのため `StructuralRebuild` と `StructuralReindex` は delete の中で発火し、
  delete を適用した後の insert での fault は試されていない。プローブでは正しく回復した（上の「検証したこと」）ので、
  挙動ではなくテストの穴。
- 修正案: 「n 回目に一致したとき発火する」注入（またはテスト用の splice フック）を足して、insert の
  `StructuralRebuild`/`StructuralReindex` での fault と panic を試すケースを加える。

### n1（nit）: J2b への引き継ぎ
- `Op::Splice` の構造ステップには `StructuralCalc` を置く場所が無い。C3c（#264）のフックは
  `accept_structural` の中で `take_structural_calc()` を読むので、splice では 1 回の呼び出しで記録が 2 つ出る。
  J2b は `SpliceStep::Structural` ごとに記録を持たせる必要がある。今回の指摘ではなく、J2b のタスク仕様に書いておくべきこと。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
