# PR #868 レビュー（Opus, round 2）

対象: impl/opx-m2-a-write @ 3712b4db0bf7bf27bd9aaa2520caa18fb484af6b（main の取り込み dd835116 を含む）

## 結論（先に）
round 1 の M1 と M2 は解消した。M1 は案 (a)（挙動はそのままにして文書を直す）を選び、ADR-0024 note (c)、ADR-0039 § 10 の c77 の行、toml の reason が実際の挙動と合った。pytest も両方の向きで固定された。
M1 のために oracle 1 に入った 2 つの緩和は、どちらも必要以上に広い。ただし緩めたのは安全側の検査（過剰な strip と、changed set の下限）だけで、出力の誤りを隠す経路は見つからなかったので Minor とした。
main の取り込みでの手書きの衝突解消は正しい。CI はまだ pending。
**converged: yes**（Blocker 0 / Major 0 / Minor 2 / nit 0）。マージは CI 全緑を待つこと。

## 前ラウンドの解消状況
- M1: 解消。ADR-0024 L1698–1704 と ADR-0039 § 10 の c77 の行が「入力を先に書くと strip され、ファイルからも消える（history independence）」と書くようになった。
  `test_constant_in_a_result_cell_stays_without_input_writes` と `…_is_stripped_when_inputs_were_written_first` で両方の向きを固定した。
  生成器は Grid を読む式（`A1:A3*2`、`SUM(B1:C2)`）も引くようになった。
- M2: 解消。`_core.py` L193 で `data_only` を拒否し、bytes が変わらないことを pytest で確かめている。
- m1: 見送り。理由は受け入れる（下の (b)）。
- m2: 解消。`resolve` を先に行い、anchor が範囲の先頭でないときは shadow 上で `plan_array_formula` を走らせる。そのため拒否は sequential と同じ順と種類になる（下の (c)）。
- m3: 受け入れる。等価な変異という主張は、round 1 の私のプローブ（変異を入れて配列 op を truncate で切っても、fresh と同じ bytes）と一致する。
  固定ケース `truncate_across_the_array_op_frees_the_result_cells` とコメントが入り、note が求める `false` の分岐も残っている。
- n1: 解消。

## 依頼された確認点
- (a) 2 つの緩和: m1-new と m2-new に書いた。どちらも Base の配列や anchor 自身まで除外しているが、除外されるのは過剰な strip と changed set の下限の検査だけ。
  出力の誤り（古い cache が残る、`dimension` が足りない）は、cache 述語と C5 の corner 検査が別に見ている。
- (b) m1 の説明（Journal も、Base の式 cache セルに op が書いた定数を残すので、Journal 側を厳しくすると cache/deps で誤って落ちる）は受け入れる。
  「入力を先に書いたら Journal は strip する」は、Rust の固定ケースではなく pytest だけで固定されている。Python ジョブが毎 PR の CI で回るので、穴としては小さい。
- (c) `plan_array_formula` は `check_editable`・census の参照・`CellIndex::new` だけを行い、shadow を変えない。`with_workbook` は `settle` するだけで、log には書かない。
  拒否の順は、sheet → editable → 暗黙の参照 → 範囲の終わり → anchor で、sequential と同じ。anchor が範囲の先頭なら、後で `rows`/`cols` を引き算しても負にならない。
- (d) 受け入れる（上の m3）。
- (e) `git show --remerge-diff dd835116` を確認した。すべて足し合わせの衝突で、両方のブロックを残している（`_native.pyi`、`workbook.rs`、`public.rs` の閉じ括弧、toml、ADR-0039 § 10）。
  ADR-0039 では、main 側の「Upstream documentation examples」の行（`NamedStyle` を外した版）を採り、古い版を捨てた。
  toml は `tomllib` で読めて、c77、c78、c72、c73 の 4 つの `[[difference]]` がそろっている。`docs/compat/openpyxl.md` は次のコミットで作り直され、`pass=69, known=33` の 1 行になっている。
  衝突の印は残っていない。マージコミットのメッセージにも解消方法が書いてある。

## Findings

### m1（Minor）: strip-subset の緩和がすべての結果範囲（Base の配列と anchor 自身を含む）に効く
- 根拠: `predicates.rs` L1577–1590 は、Journal の出力にあるすべての `result_ranges` のセルを `allowed` に入れる。範囲には anchor のセルも含まれる。
  そのため「Journal が Base の配列（anchor の cache と結果セル）を余計に strip する」R3 の過剰な strip は、oracle 1 の strip-subset で見つからなくなる。コメントの `shortcut:` にも書かれている。
  過剰な strip は安全側（出力は正しく、cache が減るだけ）なので Minor とした。
- 修正案: 対象を、Base に同じ id の配列 anchor が無い範囲（この session の配列）の **anchor 以外のセル**に絞る。
  `b.sheets[si].result_ranges` に `b.pos` で対応する anchor があれば外す。

### m2（Minor）: `dimension` の changed set の検査が、結果範囲の anchor 自身も外す
- 根拠: `predicates.rs` L1157–1161 の `in_array` は、範囲の先頭のセル（anchor）も含む。
  そのため「配列 anchor が changed set から漏れる」変異があると、ここで見逃す。さらに C5 の corner の下限も `rec.changed.contains(id)` が前提（L1180 付近）なので、両方の検査をすり抜ける。
  今の実装では anchor は changed set に入るので、出力は正しい。
- 修正案: `in_array` を `at != a` の結果セルだけに限る（anchor は今までどおり changed set に入っていなければならない）。
  合わせて m1 と同じく、Base の配列の範囲は外す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）。m1 と m2 は follow-up でよい。マージは CI（Python ジョブを含む）が全部緑になってから。
