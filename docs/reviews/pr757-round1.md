# PR #757 レビュー（Opus, round 1）

対象: test/xlsx-735-base-doc @ c37c2100c1865329b060e32d98db022b42630c65

## 結論（先に）
`Pair::base_doc` の黙った fallback を `Option` にし、probe 拒否時はセル単位の述語（`check_side_with` の 2 か所）だけを飛ばす直し方は、#732 の `across.rs` `run()`（`out.rec = base.map(...)`）と同じ方針で、P の比較（seq と shadow、seq と Journal save）、`p_strip_subset_in`、`fullCalcOnLoad` の検査は残っている。
固定ケースは修正前の挙動（変異で再現）で `[cache/half1]` に落ち、PR head で通る。
飛ばす条件は sequential ライブラリだけで決まる probe の拒否なので、Journal 側のバグがこの経路を開くことはない。
Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し。起点の #735 は pr732-round1 m1 の follow-up で、本 PR で解消。）

## 確認したこと
- 固定ケース `copy::a_copy_whose_probe_refuses_a_later_structural_op_is_held_to_p`: PR head で通る（`journal::tests::copy` 33 件すべて ok）。
- 変異（修正前と同じ挙動）: `base_doc` の末尾を `Some(match probe_doc(..) { Some(..) => base.with_copies(..), None => base })` に戻すと、
  `sequential side: [cache/half1] cache: sheet 1001 …: kept <v> (None, "2"), the Base's is None` で落ちる。PR 本文の主張どおり。
- `HELD_TO_P` の数え方: `finish_with_projection` 1 回につき最大 1 回加算。`PROBE_COUNTS` も同じ呼び出しの `journal_side_record` で 1 回加算されるので、粒度は揃っていて二重計上は無い。
  どちらもリセットしない累積のスレッドローカルだが、libtest はテストごとにスレッドを作り、固定テストは差分（`held + 1`）で見ているので、テスト間の漏れは問題にならない。
  `JOURNAL_SAVE_ENABLED` は `const true` なので、`HELD_TO_P` だけが加算される経路は今は無い。
- probe の判定一致: 固定テストの `p.probe().1`（`probe_strips`）と `base_doc` の `probe_doc` は、同じ `probe_ops()` を同じ `apply_seq` で再生し、同じ条件で拒否する。
- 他の open PR で `journal/tests/{mod,copy}.rs` に触れるものは無い。

## Findings

### m1（Minor）: 飛ばすのはケース全体のセル単位の述語で、copy でないシートも含む
- 根拠: `mod.rs` `finish_with_projection` で `base_doc` が `None` のとき、`check_side_with` を sequential 側・Journal 側とも丸ごと飛ばす。
  元のシート（copy 以外）の述語は、copy の無い Base でも正しく判定できる。それでも飛ばすので、held-to-P のケースでは Journal 側のキャッシュや `dimension` の誤り（P の射影に入らないもの）が見えなくなる。
  #732 も `across` で `rec` ごと落としているので方針は同じ。生成器がこの経路にほぼ届かない（m3）ため、いまの検出力の低下は実質ゼロに近い。
- 修正案: 今回は不要。m3 で生成器が届くようになったら、copy の無い Base で copy 以外のシートだけ述語を回す形に狭めるか検討する（m3 の Issue に一行書く程度でよい）。

### m2（Minor）: 「`HELD_TO_P` は `probe_report` の skipped の部分集合」が、構造操作のあるケースでしか成り立たない
- 根拠: `PROBE_COUNTS` は `rec.structural_ops`（`!struct_log.is_empty()`）のときだけ数える。`HELD_TO_P` は copy があって `probe_doc` が `None` なら構造操作が無くても数える。
  sheet 操作だけで probe が拒否するケース（barrier が通した sheet 操作を probe だけが拒否する場合）があれば、そのケースは上限（半分以上飛んだら失敗）の外で黙って held になる。現状そういう組み合わせは見つけていない。
- 修正案: held にする前に `assert!(!self.struct_log.is_empty(), ...)` を置き、部分集合の主張を検査にする（1 行）。

### m3（Minor, follow-up Issue を推奨）: oracle 1 の生成器は `Fx::Thread` の `B2` のスレッドを消さない
- 根拠: `oracle1.rs` の `BGen::Thread` は `NOTE_CELLS`（`A1`,`C3`,`D10`,`B4`,`H1`）を対象にし、スレッドがある `B2` を指さない。
  そのため「スレッドを消した後、`B2` をまたぐ構造操作を Journal が受け付ける」経路は、copy の有無にかかわらず生成されない。
  copy の無いケースでは全述語が効くので、これは #735 の held-to-P とは別の、oracle 1 の検出力の穴（barrier が構造操作を通す経路）。
- 修正案: 追いかけ Issue にする。`Fx::Thread` のときだけ `BGen::Thread` の対象に `B2` を加える。probe はバリアを再生しないので、このケースは probe 節が飛ぶ。`probe_report` の上限（skipped ≤ total/2）を超えないか、重みを調べてから入れる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
