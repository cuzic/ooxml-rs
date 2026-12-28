# PR #748 レビュー（Opus, round 1）

対象: test/journal-dt1-dt4 @ 0cdf894723491a1f8b555f3aa61dd347d63a3c50

## 結論（先に）
DT-1 の期待値は、凍結した値も含めて ADR-0024 §7.1 と矛盾する行は無かった（`remove_formula` の 2 回目が Accepted なのは仕様どおり。下の「期待値の照合」）。
ただし DT-1 は R2 の種類のうち `value` と `shared` しか持たず、`formula`・`inline`・content-only の restore を確かめる行が無い。
これらを今確かめているのは `the_generator_hits_every_op_family_and_some_refusals` だけで、Issue #739 の 7 で PR では skip される。
決定表がその穴を埋める前提なので Major とする。converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## 期待値の照合（凍結値が仕様と合うか）
- **Refused 列**は `Pair::step` が逐次 API の拒否と discriminant で突き合わせるので、凍結しても Journal だけのバグは固定されない。
  array member の全 Lit が `ArrayResultCell`、dynamic の 2 回目が `ArrayAnchor` なのは ADR-0003（L728, L879）と `edit.rs` L1105-1111 のとおり。
- **Skipped 列（R1）**: 存在するセル（A2。3 つの fixture すべてにある）に同じ lit を 2 回書く行が Skipped なのは §7.1 R1 (a)(b)(c) のとおり。
  datetime（2 半分とも no-op）、rich（runs も等しい）、clear_value（1 回目の後も `c` が残る）も合う。shared/array のセルは (b) で除外されるので Accepted/Refused で正しい。
  empty（J10、存在しない）は R1 の対象外で Accepted が正しい。
- **`remove_formula` の 2 回目が Accepted なのはバグではない**。A2 は数式を持たないので、1 回目も 2 回目も「conditional op left alone」
  （`edit.rs` L1116 で plan から外れ、report が空なので `journal/mod.rs` L902 の `!report.is_empty()` で R1 に入らない）。
  ADR は R1 skip と conditional left alone を別物として扱う（§7.2 step 4 の L2240-2241、L1736「R1 が skip しない accepted op は applied」、R1 行末尾「A conditional op on a missing cell is applied and does nothing there」）。
  数式セル C1 に 2 回かけても両方 Accepted（プローブで確認。2 回目は数式が無いので left alone）。仕様どおり。
- **R2 列**: `revert/after_write` → Full("value")、`shared_bait/back`（Oracle B1 の共有文字列）→ Full("shared")、`shared_bait/group_back`（Group A2 の数値）→ Full("value")、
  `revert/untouched`・`repeat/after_write` → Skipped。いずれも §7.1 R1/R2 と合う。

## Findings

### M1（Major）: R2 の `formula`・`inline`・content-only restore を確かめる行が無く、PR で skip される網羅テストにしか無い
- 根拠: DT-1 の R2 期待値は `Nothing`・`Full("value")`・`Full("shared")` だけ（`FAMILY_EXPECT`）。`R2::Content` はどの行にも無い。
  `oracle1.rs` L1860 `n("formula") >= 3 && ... n("inline") >= 1` と L1863 `content >= 10` は `the_generator_hits_every_op_family_and_some_refusals` の中で、
  Issue #739 の方針ではこのテストを PR で skip する。DT-1 の doc コメントは「R2 restores a Base value in the kind the cell had」を担保すると書いている。
- 行は安く足せる（プローブで確認、Oracle fixture、どちらも finish_live 通過）:
  `[num(C1, 9), Revert]` → `(Accepted, Full("formula"))`、`[num(D2, 9), Revert]` → `(Accepted, Full("inline"))`。
- 修正案: 上の 2 行と、content-only restore になる行（例: A2 にスタイルを書いてから Base と同じ値 2 を書く。`journal/mod.rs` L1643 の分岐）を足し、`R2::Content` の期待値を 1 行以上持たせる。

### m1（Minor）: R1 の変異のうち 2 つを DT-1 が殺さない
- 根拠: `journal/mod.rs` の R1 の連言を手で変えて DT-1 だけを回した（累積で適用）。
  `R1MissingAsNoop` を true → 通過、さらに `R1SkipGroup` → 通過、さらに `R1AnyCell` → 通過、さらに `NoR1` → `row dt1/number/again` で落ちる。
  `R1SkipGroup` は ADR で J1 等価なので問題ない。`R1AnyCell`（複数セルの `write_cells` の一部だけ skip）と `R1MissingAsNoop`（存在しないセルを既定 xf と同じなら no-op 扱い）は ADR の oracle 9 の対象で、
  ledger の固定テストが殺すので今は穴ではないが、DT-1 が R1 を担保すると書いている以上、表で殺せる行があるべき。
- 修正案: `Write([(A2, 2 の再書き込み), (J10, 新値)])` → Accepted（一部だけ no-op の呼び出しは丸ごと applied）と、
  Oracle の B 列（`col/@style=1`）の存在しないセルへの `StyleK::Index(0)` → Accepted（skip されない）を足す。

### m2（Minor）: `remove_formula` の行が「数式を外す」経路を通らず、"again" 状態の意味も R1 ではない
- 根拠: state "base" の A2 は数式を持たないので、`remove_formula/base` と `/again` はどちらも conditional left alone で、R1 も数式の除去も通らない（数式を外すのは shared member の C3 だけ）。
  `EXPECT` のコメント「a repeated write skips」に反する唯一の行なのに、理由が書かれていない。
- 修正案: Base の数式セル（Oracle C1 か A5）への `remove_formula` の行を足し、`remove_formula/again` が Accepted な理由（conditional left alone は R1 ではない、§7.2 step 4）をコメントに書く。

### m3（Minor）: fixture の pairwise が lit × fixture で 8 組欠け、Sensitive が style 族に一度も当たらない
- 根拠: part A は state 2,3 を Group に固定するので、lit × fixture の 36 組のうち 8 組が無い（number・rich・datetime・remove_formula × Sensitive と、str・bool・formula・clear_value × Oracle）。
  part B は Oracle・Group・OutOfOrder だけで、Sensitive fixture（`CELL("format",…)` の依存、R3 (c) の style-sensitive strip のための fixture）に style op が当たる行が無い。
  Issue の軸は「fixture（Oracle、Group、OutOfOrder、Sensitive）を pairwise」。
- 修正案: part B の style 8 種に Sensitive の行（A1 か A2 へ）を足す。part A の欠けは state 0/1/4 の fixture の割り当てを `(l + s) % 3` から欠けが出ない式に変えるか、欠けを doc コメントに明記する。

### m4（Minor）: 前置き op と、DT-4 の復旧後の op の結果を捨てている
- 根拠: `observe` の `for op in head { let _ = p.step(..) }` と、`run_fault` の `let _ = p.step(input)`。
  前置きが両側で同じように拒否されると、行は別のことを確かめたまま通る（例: `disp_table/style` の add が拒否されれば style は `NoSuchTable` になり期待値で落ちるが、`revert/after_write` などの前置きの拒否は R2 の期待値次第で見逃しうる）。
  DT-4 の「復旧後に同じ op を受け付ける」は PR 本文の主張だが、`Err` でも通る。
- 修正案: 前置きと DT-4 の再実行を `.expect("…accepted")`（または `assert!(matches!(.., Ok(())))`）にする。

### m5（Minor）: DT-4 の part 比較は「復旧後に消えた part」を見逃す
- 根拠: `for n in pa.part_names()` は復旧後（after）の part 名だけを回す。before にあって after に無い part（例: formula 書き込みが消す `calcChain.xml`）は比較されない。
  `drive` の同じ比較から写したもので、既存の穴でもある。
- 修正案: `pa.part_names()` と `pb.part_names()` の集合が等しいことも assert する（`drive` 側も同じ修正でよい）。

### n1（nit）: 共通部品は DT-3 の structural / sheet 行をそのまま流せない
- `observe` は全 op を `Resolver::resolve` に渡すが、`GenOp::Structural`・`GenOp::SheetOp` は `unreachable!("drive runs it itself")`。
  DT-3 で `observe` に `step_structural` と `SheetGen::input` の分岐を足すことになる。モジュール doc の「later tables … build Rows and call run」はその前提を書くとよい。DT-2（barrier）はそのまま使える。

## その他の確認
- 手元（heavy.sh、debug、負荷平均 7.8）: `oracle1::table::dt` 2 本通過、20.3 秒。PR 本文の 20.9 秒と合う。CI は opt-level 1 なので許容。
- 変異: 上の R1 変異 4 つ（m1）。`NoR1` は落ちる。DT-4 は作者の `recover` 変異（next_seq）を信用し、追加の変異は入れていない。
- DT-1 の行数（60 + 53）と part A の 12 × 5 の全組み合わせ、DT-4 の 7 step × {Err, panic} = 14 行は主張どおり。DT-4 の不変量（log、next_seq、keys、open、tracked、全 part のバイト、復旧後の finish_live）は O1 の fault 節と `drive` の検査を写しており、m5 を除き過不足は無い。
- `force_full` はスレッドローカルなので、並列テストに漏れない。
- 同じファイルに触る open PR は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 1）
