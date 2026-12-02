# PR #263 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j2h @ 7551dc70593f06a5f682421e5eebab510084ddfa

## 結論（先に）
`git diff origin/core/xlsx-ej-c3c...HEAD` はテスト・fixture・proptest-regressions・review ファイルだけで、#264 に対する本番コードの差分は無い。
round 1 の M1（Journal 側レコードへの構造記録の配線）と M2（逐次側記録を white-box の `take_structural_calc()` から取る、
Base 由来のプローブ strip を Journal 側の構造集合に足す）は挙動で解消を確認した。M2 の「プローブ strip を全セルに足す」は
ADR のプローブ節（targets のみ）より厳しいが、cache の他の節と合わせると正しい Journal を落とさない（下の「判断」）。
残りはテストの穴と報告の配線で、Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`Pair::journal_side_record`（mod.rs:570）が `structural_strips`・`structural_calc_chain`・`structural_full_calc` を
  逐次側から渡し、`finish` はこれを使う。calcChain/fullCalc を Journal 自身の `StructuralCalc` から取る件は TODO(J2b) として明記。
  ただし配線のうち「逐次側記録を渡す」行は、どのテストにも固定されていない（m1）。
- M2: 解消。逐次側は `take_structural_calc()` の strips を op 前のモデルで id に写し、出力差分はそれに含まれることの assert に回った。
  レビュアーの再現（A1=7、A1=1 に戻す、`insert_rows(Sheet1, 1, 1)`、B5 = `OFFSET(A1,2,0)`）をプローブで実行:
  逐次記録は `{B2, C2, C3, C4, Sheet2!A1}` で B5 を含まない（C3c は op 時に cache を持つセルだけを列挙する）が、
  Journal 側の集合はプローブから `C1, B3, B4, B5, B6` を得て B5 を含む。手で B6 に Base の `<v>3</v>` を戻した出力は失敗し、
  無変異の逐次出力は Journal 側レコードで Ok（過剰に締めていない）。変異「プローブの extend を外す」は
  `a_cell_stripped_earlier_is_still_in_the_journal_records_structural_set` で落ちる（journal::tests 258 passed / 1 failed）。
- m1: 部分的に解消。`probe_report()` が skipped/total を出し 50% 超で落ちるが、呼んでいるのは単体テスト 1 つだけ（m2）。
- m2: 解消（`by_id.rs`）。
- n1: 解消（`Doc::id` がモデルに聞く）。

## 判断: M2 の解決は ADR に忠実か
- ADR Test oracle 1 の構造方向（round 8 M6）は「その op の ADR が strip するセル（white-box, by id）」で、プローブ節（round 9 M1）は
  「逐次記録は op 時に formula を持っていたセルしか列挙しない」ことを前提に、**log op が target したセル**に限って Base からのプローブで補う。
  C3c の記録はさらに狭く「op 時に cache を持つセル」なので、ADR の文言どおり targets に限ると、再現の B5（target ではなく、A1 の依存先）が漏れる。
  PR はプローブ strip を targets に限らず構造集合に足しており、ADR より厳しい。
- 過剰に締めていないこと: Journal 出力で `<v>` を保てるセル X は、half 1 で値が Base と byte 等価、`cache/own` で X 自身の内容が Base と等しく、
  `cache/deps` で X が読むセルも Base と等しい（逐次の構造 op は書き換えられた式の依存先も strip する。`Sheet2!A1*1` を足した fixture で確認、
  逐次側は Ok）。このとき X の周りの状態はプローブ（Base + 構造 op だけ）と一致するので、プローブが strip した X の Base `<v>` は古い。
  したがって「記録 ∪ プローブ」は正しい Journal 出力を落とさない。
- 弱めていないこと: プローブが拒否したケースでは足さない（ADR どおり skip、数える）。そのとき逐次記録だけが残る。
- ADR への記録: 「Journal 側の構造集合 = 逐次記録 ∪ プローブ strip（全セル）」は ADR のプローブ節より強い運用なので、
  J2b のタスク仕様か ADR-0024 の post-acceptance note に 1 行書いておくとよい（指摘にはしない）。

## Findings

### m1（Minor）: 逐次側記録を Journal 側に渡す配線（M1 の本体）がどのテストにも固定されていない
- 根拠: `journal_side_record` の `rec.structural_strips = self.seq_rec.structural_strips.clone();` を消す変異は
  journal::tests 全体（259 passed）で生き残る。`the_journal_side_record_carries_the_sequential_structural_record` は
  `after_insert()` を使うが、そこではプローブ strip が逐次記録と等しい（`the_probe_equals_the_sequential_record_without_keyed_ops`）ので、
  プローブの extend だけで assert が通る。差が出るのはプローブが拒否するケースで、プローブ（コミットしていない）:
  3-D 版 `position_workbook()` で `Sheet2!A1 = 5`（3-D 式を消す）、`insert_rows(Sheet1, 0, 1)` → 逐次は Ok で
  記録 `{B1, C1, B2, C2, C3, C4}`、プローブは拒否（`probe_refused = true`）。変異下では Journal 側の構造集合が空になり、
  構造方向が黙って消える。
- 修正案: このケース（または同等の probe-refused ケース）で `rec.structural_strips ⊇ seq_rec.structural_strips` と、
  手で戻した Base `<v>`（例: C4 → C5 の `SUM(MyRange)`）が `[cache/structural]` で落ちることを assert するテストを足す。

### m2（Minor）: `probe_report()` は単体テストからしか呼ばれず、生成ケースの実行に繋がっていない
- 根拠: 呼び出しは `by_id.rs:273` だけ。カウンタはプロセス全体の static なので、J2b で `STRUCTURAL_OPS` を入れると、
  閾値 assert の結果がテストの実行順（同じプロセスで先に proptest が走ったか）に依存し、生成ケースの skip 率は検査されない。
- 修正案: J2b で、構造 op を引く proptest（`sequential_equals_shadow_on_the_position_fixture` や 20k 実行）の末尾で、その実行のカウントだけを
  集めて報告・閾値判定する（Tally に載せる）。単体テストからは呼ばない。

### n1（nit）: M2 の固定ケースの出力側 assert は別の節でも通る
- 根拠: `a_cell_stripped_earlier_...` の stale 出力は、プローブの extend が無くても `[cache/deps] Sheet1!B5 keeps a <v> but Sheet1!B3 changed in content`
  で失敗し（B3 の式 `CELL("address",A3)` が構造 op で書き換わる）、`e.contains("B5") || e.contains("structural")` を満たす。
  変異を落としているのは前半の集合の assert だけ。
- 修正案: 出力側は `[cache/structural]` を含むことを要求するか、`cache/deps` に掛からない fixture セル（依存の無い `ROW()` 系など）で組む。

### n2（nit）: PR 本文の一部が古い
- 根拠: 「`journal::tests::structural` (11)」（今は `by_id`、13 件）、「C3c ... (not merged)」（今は #264 に積み上げ、逐次記録は C3c から取る。
  プローブは差分のまま）。
- 修正案: 次の push で本文を直す。

## 確認したこと
- レビュー中に push された ca676851（position fixture の proptest の `#[ignore]` を外すだけ、テストのみ）も見た。緑かどうかは CI で確かめる。
- 本番コード差分なし（`git diff --stat origin/core/xlsx-ej-c3c...HEAD`: tests 6 ファイル、proptest-regressions 1 行、review ファイル）。
- 無変異で `journal::tests::by_id` 13 passed。journal::tests 全体は上の 2 つの変異下で実行（259 件、11 ignored）。全体の緑は CI を見る。
- `note_structural` の assert（差分で見た strip ⊆ 記録）は、再現と 3 つの fixture の逐次実行で成り立つ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
