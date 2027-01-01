# PR #906 レビュー（Opus, round 1）

対象: impl/adr0041-move-journal @ c718544fadc22a7cc3a9f8c29e959546684c46e6

## 結論（先に）
Journal 側の move（epoch を閉じる、シャドウで逐次 op を呼ぶ、changed set、echo の終了、id で記録して再生）は
ADR-0041 § 3 どおりで、壊れたファイルや黙ったデータ損失は見つからなかった。故障注入のプローブでも、
再生による巻き戻しと保存結果は双子の Journal と一致した。ただし、逐次 op に足した新しい拒否（`OutOfOrder`）にはテストがまったく無い。
これを外す変異は、PR の範囲のテストを全部通過する。AGENTS.md の「新しい拒否には Err ⇒ byte-identical テストを付ける」に反するため、
**converged: no**（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。PR #904 の n1・n2 は反映済み（`features.rs` のコメント、chart-ex テストを `StructureBlocked` だけに絞った）。

## Open questions への判断
- (a) 書き換えたセルにスタイル印を付けるのは、ブックがスタイル依存のときだけ: ADR-0024 R3 (c)（依存のないブックでは、スタイル書き込みは seed にならない）と、
  ほかの epoch を閉じる op の扱いに合っている。ADR 本文の「with content and style marks」との差は Delivery 3 の note に書いてあるので、これで可。
- (b) 生き残った変異「追跡中で書き換えたセルに `differs` を立てない」は**等価ではない**（m1）。
- (c) `Fx::Move` は `Focus::Move` のときしか選ばれない。ただし `GenOp::Move` は `struct_or_sheet_s(None)` に重み 2 で入っているので、
  `op_s`・`structural_case_s`・`paired_case_s(true)` を使う既定の生成器（compaction、truncate、fast、ledger、bisim）は、
  既定の fixture 上で move を引く。到達フロアは、§ 1.4 の拒否 6 種と 4 方向の重なりを押さえている。足りない点は m3。
  フロアのテストは `skip_in_pr` で、owner の停止で全件実行もしていないので、最初に回るのは main の CI になる（マージ後に main が赤くなる恐れがある）。
- (d) `refused()` は Journal の状態、「その op を見なかった Journal」との保存結果の一致、prefix が空のときの入力とのバイト一致、
  拒否のあとに続けた書き込みを確かめている。十分だが、新しい `OutOfOrder` が抜けている（M1）。

## Findings

### M1（Major）: 逐次 `move_range` に足した `OutOfOrder` 拒否にテストが無い
- 根拠: `sheet_ops/grid/move_range.rs` L358 の `self.indexes[&sheet].target_rows(&part)?;` を消す変異を入れた。
  `cargo test -p ooxml-xlsx-oracles --lib -- journal::move_range::`（13 件）と、
  `cargo test -p ooxml-xlsx --test move_range --test move_range_refusals`（23 + 14 件）は全部通った。
  逐次側にも Journal 側にもこの拒否のテストは無く、PR の変異表にも載っていない。この行が無いと、Journal は `target_snapshots` が `None` を返し、
  「a move was accepted, its cells unread」の `Internal` になる。行があればきれいな拒否になる。だから、この行は効いている。
- 修正案: 行が順不同のシートを使い（oracle1 の `Fx::OutOfOrder` の Sheet2 など）、2 つのテストを足す。
  1 つは `tests/move_range_refusals.rs` で、`OutOfOrder` を返し、出力が入力とバイト単位で同一であることを確かめる。
  もう 1 つは `a_refused_move_changes_nothing_and_the_session_goes_on` に足す行で、Journal の拒否と、拒否のあともセッションが使えることを確かめる。

### m1（Minor）: 変異「書き換えた追跡中セルに `differs` を立てない」は等価ではない（テストの穴）
- 根拠: R2 で元に戻したセルは `tracked` に残り、`differs == false` になる。プローブ
  `[formula("E1","B2"), formula("E1","SUM(B2:C3)"), mv(0,"B2:C3",0,3,false)]` に、移動の直前で `tracked_differs() == [(E1, false)]` と表示される。
  変異を入れると、`check_full` が `[dimension] sheet 0: E1 differs from the Base but is not in the changed set` で落ち、changed set から `0!E1` が消える。
  変異が無ければ通る。
- 修正案: このプローブをテストとして加え、PR の変異表を「caught」に直す。

### m2（Minor）: move の故障注入テストが無い（ADR § 3 の reach/coverage）
- 根拠: `reachable(MoveRange)` は `vec![]` を返し、move を対象にした故障注入テストも無い。name 操作（`names.rs`）と table rename（`tables.rs`）には
  `a_fault_in_..._is_undone_by_replay` がある。`tables.rs` の型をなぞったプローブでは `StructuralRebuild` に到達し、
  `Internal` の seq は n+1、Journal は壊れず、双子と状態・シャドウ・保存結果が一致した。挙動は正しい。
- 修正案: そのプローブを `a_fault_in_a_move_is_undone_by_replay` として加える（`#[cfg(feature = "fault-injection")]`）。

### m3（Minor）: 生成器の到達フロアに「書き換えた場所の種類」と一部の拒否が無い
- 根拠: ADR § 3 は、生成器が F・X・U・E の参照、共有数式のグループ、名前、CF/DV の数式に届くことを求めている。
  `the_generator_reaches_every_refusal_and_overlap_direction` のフロアは拒否と重なりと translate だけで、
  受け入れた move が名前・CF・DV・共有グループの引き継ぎを実際に書き換えた回数は数えていない。
  `ImplicitIntersection`（`=@B2` を 1 セル置けば作れる）と `AttributeRef` は `move_workbook` に足せるのに、Journal 側の拒否テストにも無い。
  Journal の拒否の経路は 1 本なので、挙動の危険は小さい。
- 修正案: `MoveReport::rewritten` の場所の種類（`defined name`、CF、DV、`formula` の引き継ぎ）ごとに件数とフロアを足す。
  `ImplicitIntersection` の行を拒否表に足す。

### m4（Minor、#904 からある問題）: 反転した `CellRange`（first > last）を受け入れ、キャッシュだけ消す
- 根拠: `CellRange` のフィールドは pub で、`Blk::of` は正規化しない。`move_range(CellRange{first:C3,last:B2}, 0, 3, false)` は
  `Ok(MoveReport{moved:[], rewritten:[]})` を返すのに、Sheet1!E1 と Sheet2!A2 の `<v>` が消え、`calcPr` に `fullCalcOnLoad="1"` が付く。
  Journal も同じく受け入れて記録する（両者は一致するので oracle は通る）。
- 修正案: 正規化するか、`InvalidArgument` で拒否する（逐次側と Journal 側の両方。Err ⇒ byte-identical）。follow-up でよい。

### m5（Minor）: `Pair::step` が、モデルの行窓を超える move を黙って `Ok(())` にする
- 根拠: `past_model_window` は `drive` で引いた op を飛ばすためのものだが、`Pair::step` の先頭でも `return Ok(())` する。
  構造操作のあとに `step` を直接呼ぶテストでは、move を検証しないまま成功に見える。
- 修正案: 飛ばすのは `drive` だけにし、`step` では panic して呼び出し側に知らせる。

### nit
- 変異表の「rewritten tracked cell not `differs`」は「SURVIVED (likely equivalent)」と書いてあるが、m1 のとおり等価ではない。

## 確認したこと（問題なし）
- calcChain フラグをどの計算ポリシーでも記録へ載せる変更は、`grid.rs` の構造操作と同じ形（フラグは無条件、削除だけ `!deferred`）。
  `chain && !deferred` に戻す変異は `journal::move_range::` の 5 件で落ちる。
- `dimension` を、移動前にセルがあった S ∪ D の位置まで広げる変更は、Journal の C5（changed set で広げる）と合わせるためで、ADR の note に書いてある。
  ただし戻す変異は PR の範囲のテストを通過する（dimension が古い fixture でしか差が出ない）。逐次側に 1 件固定テストがあると良い（M1 の修正と一緒でよい）。
- 書き換えたセルの検出は `RewrittenLocation` の `"<A1> formula"` を読む。共有グループの引き継ぎ（F4）も `record` されるので漏れない。
  データテーブルの `r1`/`r2`（`formula/@r1`）は記録されないが、数式本文は変わらず、oracle 側の検出とも一致する。
- 再生は id で記録した角を、その時点の id ベクタで解決する（`replay_log` が構造操作を順に当て直す）。列全体の move も再生で一致する。
- 他の open PR（#905、#903、#497、#196）は、触るファイルがこの PR と重ならない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 1）
