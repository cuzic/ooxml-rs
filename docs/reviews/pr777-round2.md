# PR #777 レビュー（Opus, round 2）

対象: test/xlsx-761-thread-b2 @ 8abd02bff217685c7ac6419e4c4e2a661fb08261

## 結論（先に）
M1 は解消した。新しい述語 `removes_b2s_thread_then_deletes_b2` が数えるケースは、決定的シード（CI が回すもの）で 10 件中 10 件、
ChaCha の 7 シードを合わせると 62 件中 61 件が「スレッド削除を外すと B2 の削除が拒否される」ケースだった。残る 1 件は、シート操作で
シート 0 が別のシートに入れ替わった後の削除で、これは Minor（m1）とする。変異 2 種（挿入だけ、スレッド削除の腕を外す）はどちらも網羅テストで落ちる。
round 1 の m1（truncate の Thread seed）の固定テストは元の縮小ケースと一致する。converged: yes。

## 前ラウンドの解消状況
- M1（述語が削除の要らない操作を数える）: 解消。下の (1)(2)(5) のとおり、挙動で確かめた。
- m1（truncate.txt の Thread seed が死んだ）: 解消。`thread_copy_revert_case` は `dfb30f1e…` の縮小ケース
  （`Revert` 2 件、`SheetOp(SheetG { kind: 8, which: 138, name: 0 })`、`Revert` 5 件、`fault: None`）と op 列が一致し、`k = 3`、`save_at = None` も同じ。

## 調べたこと（プローブと変異は worktree の中だけで行い、コミットしていない）
- (1) 述語の正しさ: 網羅テストと同じく 300 ケースを引き、述語が数えたケースから `Barrier(Thread(THREAD_B2))` を全部外して `drive` し直し、
  B2 を消す削除（`!insert && at <= 1 && at + count > 1`、シート 0）が受け付けられないことを確かめた。あわせて元のケースを `finish_live` まで流し、
  held-to-P にならなかった件数を数えた。

  | シード | 述語が数えた件数 | 外すと拒否 | held-to-P でない |
  | --- | --- | --- | --- |
  | deterministic | 10 | 10 | 9 |
  | ChaCha [1;32] | 7 | 7 | 6 |
  | ChaCha [2;32] | 11 | 11 | 8 |
  | ChaCha [3;32] | 7 | 7 | 6 |
  | ChaCha [4;32] | 5 | 5 | 4 |
  | ChaCha [5;32] | 7 | 7 | 5 |
  | ChaCha [6;32] | 9 | 9 | 8 |
  | ChaCha [7;32] | 6 | 5 | 3 |

  件数は PR 本文の値と一致する。例外の 1 件は m1 に書いた。閾値 4 に対して、決定的シードは 10 件あり、その全部が経路にあたる。
- (2) 固定 4 ケース: 「スレッド削除を外すと `struct_log` が空（削除が拒否される）」の assert は、round 1 で問題にした挿入 2 件を削除に替えたうえでの検査で、
  経路を固定する意味がある。`held` が false の 2 件（copy なし）は `held_to_p` が増えないことを assert するので、比較が飛ばされれば落ちる。
  copy のある 2 件を held 扱いにしているのは PR 本文どおりで、固定テストの目的（到達）には足りる。
- (3) ほかの floor への影響: 変更前（40e6f86e の親）と PR の決定的シードでの値を比べた。

  | テスト | 変更前 | PR | floor |
  | --- | --- | --- | --- |
  | tab colour（drawn / logged / 拒否 / シート操作あり） | 52 / 32 / 20 / 10 | 39 / 26 / 13 / 9 | – / 20 / 10 / 5 |
  | copies（logged / session / GUID / strips / marks） | 99 / 5 / 6 / 25 / 42 | 86 / 5 / 5 / 31 / 36 | 30 / 2 / 3 / 5 / 10 |
  | name ops（drawn / logged） | 61 / 41 | 57 / 41 | – / 30 |
  | table renames（renames + columns） | 28 + 10（320 件） | 26 + 11（480 件） | 10 + 10 |
  | oracle 8 coverage（cut / structural） | 196 / 126 | 190 / 135 | 50 / 50 |

  下がり方は、変わるのが Thread fixture の半分（全体の 1 割）だけであることと合っている。検出力が大きく落ちた floor は無い。
  - 320→480: 妥当と判断する。変更前でも column renames は 320 件でちょうど floor の 10 で、余裕がもともと無かった。時間は単体（debug、1 スレッド）で
    320 件 約 106 秒 → 480 件 約 158〜171 秒（+55〜65 秒）。copies（384 件）など同じ規模のテストがほかにもあり、crate のテストは並列で回るので許容範囲。
    ただし floor は乱数の流れに敏感で、生成器の構造だけを変えた別の流れでは 480 件でも column renames 5 件、copies of a session sheet 1 件、
    tab colour の拒否 7 件になった（どれも floor 未満）。これは PR 以前からの性質なので、この PR では止めない（m2）。
- (4) m1 の固定テスト: 上のとおり元の縮小ケースと同じ。`truncate_after_a_copy_on_the_thread_fixture` は通る。
- (5) 変異: `across` を挿入だけ（`insert = Just(true)`）にすると網羅テストは 0 / 300 で落ち、B2 の腕からスレッド削除を外しても 0 / 300 で落ちた。
- 手元で回したもの: `journal::tests::oracle1` と `journal::tests::truncate` の該当テスト（固定テスト、網羅テスト、各 floor、oracle 8 の網羅）は PR の head で全部通った。

## Findings
### m1（Minor）: 述語の「シート 0」はシートの並べ替えを追わず、別のシートの削除を数えることがある
- 根拠: ChaCha [7;32] の 1 件。`Rename`、`Barrier(Thread(5))`、copy 2 回（2 回目が source 2 = スレッドの無い Sheet2 を position 0 へ）、
  その後シート 0 の行削除 at 1 count 3。削除の時点でシート 0 はスレッドの無いシートのコピーなので、スレッド削除が無くても受け付けられる。
  決定的シードでは起きず（10 / 10）、全シードで 62 件中 1 件なので、網羅テストの保証は実質変わらない。
- 修正案: 述語で、スレッド削除のシートと削除のシートの id（`p.model.sheet_id` などで、各 op の時点のもの）が同じことを確かめる。
  それが重いなら、述語の doc コメントに「シートの並べ替えは追わない」と書く。

### m2（Minor）: 決定的シードの floor が乱数の流れに敏感で、同じファイルを触る #781 との組み合わせで動く
- 根拠: #781 も `oracle1.rs` の生成器（`bgen2_s` に `Active` の腕）を変え、`the_structural_generator_draws_table_renames` を同じく 320→480、
  copies を 384→640 にしている。どちらかがマージされると、もう一方の決定的な流れが変わり、column renames（floor 10）や
  この PR の到達（floor 4）が変わる。(3) のとおり、別の流れでは 480 件でも column renames が 5 件だった。
- 修正案: 後からマージする側は main を取り込んで CI を回し直す（同じファイルに触るので、取り込みなしのマージの条件にも当たらない）。
  floor の流れへの依存は follow-up の Issue にする（例: column rename だけを引く小さな生成器で数える、または複数シードの最小値で floor を決める）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
