# PR #805 レビュー（Opus, round 2）

対象: test/xlsx-791-floors @ 0d921b665340da51a630353cd7bf243848cfc83a

## 結論（先に）
M1・M2 は直った。`the_oracles_generators_draw_every_arm` は、焦点のテストが数える腕を本物の生成器（`structural_case_s`、
その `fault_s`）ですべて数えている。本物の生成器だけで腕を 1 つずつ 0 にする変異は 6 種とも落ち、10 個の ChaCha シードでも
floor を割らない。受理の側は、fixture と op の生成が焦点の生成器と共通なので、焦点のテストが見ている。converged: yes
（Blocker 0 / Major 0。nit 2）。

## 前ラウンドの解消状況
- M1（網羅テストが本物の生成器の到達を見ない）: 解消。表の腕、name の腕を本物の生成器だけで 0 にすると新しいテストが落ちる
  （PR で確認済み。下の表で再確認）。
- M2（`fault_s` の各 step の到達）: 解消。同じテストで 7 step がそれぞれ 3 回以上引かれることを見ている（`fault-injection` のとき）。
- n1（part-two の view_selection）: 対応不要のまま。

## 確認したこと
### (1) 腕の網羅
焦点のテストが数えるもの（Structural、Copy、Names、TabColor、Table の rename と column rename、Thread fixture の B2）と、
新しいテストの分類は一対一で対応する。`Focus` が変えるのは `struct_or_sheet_s` の重みと slot、Thread fixture の選択だけで、
B2 の分岐（`b2`・`across`）や `sgen_s`・`table_g_s` などの中身は焦点の生成器と共通。したがって本物の生成器だけで変わり得るのは
腕の重みで、それは新しいテストが数えている。

本物の生成器だけ（`focus.is_none()` のとき）で腕を 0 にした変異（コミットしていない。新しいテストのみ、`--all-features`）:

| 変異 | 結果 |
| --- | --- |
| copy の腕を 0 | 落ちる（copy 27 / floor 60。残りは汎用の sheet の腕の kind 8・9） |
| tab colour の腕を 0 | 落ちる（0 / 50） |
| 構造 op の腕を 0 | 落ちる（69 / 150。残りは B2 の分岐の `across`） |
| B2 の分岐の `Thread(THREAD_B2)` を 0 | 落ちる（0 / 20） |
| name の腕を 0 | 落ちる（0 / 50） |
| 表の腕を 0 | 落ちる（table rename 0 / 35） |

copy と構造 op は 0 にしても別の経路から残るが、floor との差は 2 倍以上ある。

### (2) 引いた数だけで足りるか
足りる。受理・拒否は fixture と op の中身で決まり、どちらも焦点の生成器と本物の生成器で同じコードを通る（fixture の重みも
Thread 以外は同じ）。確認に、copy の新しい名前をすべて既存の `sheet1` にする変異（両方の生成器で copy が全部拒否される）を入れた。
新しいテストは通る（引いた数は変わらない）が、`the_structural_generator_draws_copies` が落ちる（logged 4 / floor 30）。
fixture が変わって全部拒否される変化も、同じ fixture を使う焦点のテストの「受理の floor」で捕まる。本物の生成器だけで受理率が
落ちるのは、腕の重みの組み合わせ（ある op の前に別の op が来る頻度）が変わる場合に限られ、それは (1) の件数の floor の範囲。

### (3) 揺らぎ
新しいテストを ChaCha のシード 1〜10（`[s; 32]`）で回した最小値と floor:

| 腕 | 決定的シード | 10 シードの最小 | floor |
| --- | --- | --- | --- |
| structural | 512 | 464 | 150 |
| copy | 191 | 150 | 60 |
| name | 137 | 121 | 50 |
| tab colour | 171 | 121 | 50 |
| table rename | 96 | 87 | 35 |
| column rename | 96 | 94 | 35 |
| B2's thread | 57 | 57 | 20 |
| fault step（各） | 7〜49 | 5 | 3 |

10 シードとも通った。腕の floor は最小値の 1/3 前後で頑健。fault step は n1 のとおり余裕が小さい。

焦点のテストと網羅テスト（`journal::tests::oracle1` の 78 本、`--all-features`）は head で全部通った。
`the_structural_generator_removes_b2s_thread_before_a_delete_of_b2` は 240 件中 28 件。

### (4) main の取り込み（c740eb09）
`git show --remerge-diff c740eb09` の衝突は 2 か所とも、main が #779 の後で件数を増やした（240 件、800 件）箇所を、
このブランチの焦点の生成器（100 件、240 件）に置き換えたもの。floor は変えていない。マージコミットのメッセージと一致する。
main の DeclaredFont の腕は衝突せずに入り、取り込み後の head で floor はすべて通る。

### (5) ADR-0031 の note
「本物の生成器では引いた件数を、焦点の生成器では引いた後（受理・拒否、GUID、継承したマーク、B2 の経路）を見る」という分担、
焦点の重み（6 倍、slot 2 倍、Thread fixture のみ）、`focused_case_s(None)` が乱数の流れを変えないこと、floor を下げていないこと
（差分の `assert` に変更なし）が書かれていて、コードと一致する。

## Findings
### n1（nit）: fault step の floor 3 は余裕が小さい
- 根拠: step 0・4・5 は 480 件で期待値が約 9 件（`fault_s` の重み 1/17、fault は 1/3 のケース）。10 シードの最小は 5。
  Poisson(9.4) で 2 以下になる確率は約 0.45% で、3 step あるので、乱数の流れが動くたびに約 1% で割れる。
- 修正案: 対応は任意。気になるなら floor を 2 にするか、件数を増やす。

### n2（nit）: コメントの件数が古い
- 根拠: `the_structural_generator_accepts_and_refuses_structural_ops` の「(180 on the oracles' generator)」は、main 取り込み後は 240。
  `the_structural_generator_removes_b2s_thread_before_a_delete_of_b2` の doc の「#791: 15 of 240」は、取り込み後の head では 28 of 240。
- 修正案: 次に触るときに直す。

## 他の PR との干渉
`oracle1.rs` と ADR-0031 に触る open PR はこの PR だけ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）
