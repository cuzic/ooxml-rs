# PR #336 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3e-a @ 60841d1fc3bab6212b1b52bd1f45cba2ffeaa8e3

## 結論（先に）
oracle 13 の強化（dirty part 全体、census / graph / sst 逆引き / Base counts / sheet id）は効いている。
ただし `Pair::finish` の「chart の後に structural op があれば chart part の差は全部許す」は誤診にもとづく緩めで、
owner decision 4 の厳密な許容を構造 op のあるケースで丸ごと無効にしている（M1）。製品のバグではなく、
直すのはハーネスの Base 参照。converged: no（Major 1）。

## Findings

### M1（Major）: chart → structural op の許容は誤診で、chart part の任意の差を通す
- 再現（seed 5f82b6dd: Position、`Content(Hot(0), Revert)` = `A1` に Base 値 1 を書き戻す、`AddChart` over
  `Sheet1!$C$1:$C$3`、`delete_cols(0,1)`）。各側の chart の `numRef`（probe、コミットしない）:
  - 逐次: `<c:f>Sheet1!$B$1:$B$3</c:f>` … `ptCount 3`、`pt idx=1 →3`、`idx=2 →4`（idx 0 なし）
  - Journal（shadow も save も同じ）: 同じ `c:f`、`idx=0 →19`、`idx=1 →3`、`idx=2 →4`
- 逐次側は structural op で chart の点を「更新」していない。構造 op 後の `B1 = SUM(#REF!)` などは両側ともキャッシュが
  剥がれるが、chart の点は両側とも AddChart 時点の値のまま（逐次の 3, 4 も同じく古い）。
  差は idx 0 だけで、これは **AddChart の前**に起きている: 逐次は `A1` への書き戻しで `C1`（`SUM(A:A)`）の
  キャッシュを剥がしたので点がなく、Journal は R3 の net 規則で Base キャッシュ 19 を残す。これは ADR-0024
  post-acceptance note「J2e chart-sheet cache validation」の **Allowed difference（PR #278 M1, owner decision (1)）**
  そのもの（「the only permitted difference is a `c:pt` … that the Journal's `numCache` has and the sequential one
  lacks」、値は「the Base cache of a cell whose content and inputs are back to Base」、古さの判定は AddChart 時点の
  `save(prefix)` 比較）。prefix 比較はこの seed で通る。よって Journal の点は ADR の言う意味で stale ではなく、製品のバグでもない。
- 許容を外して `finish` を走らせると、失敗理由は
  `Sheet1!$B$1:$B$3[0]: the Journal's 19 is not the Base cache of a cell back to Base`。
  `chart_output_allowance` の `base_lookup` が chart の**現在の** `c:f`（列削除で `$B`）で Base を引き、Base の
  `B1`（`ROW()` = 1）と比べている。正しくは Base の `C1`（19）。壊れているのはハーネスの Base 参照で、構造 op を逆写像していない。
- いまの許容（mod.rs `finish`、`chart_then_structural`）は `diff_keys` が `xl/charts/chart*` だけなら **何でも** Ok にする。
  `c:f` の書き換え、`ptCount`、点の値、余分な点、どれも通る。ADR の note は「the comparison accepts exactly the case above」
  と書いており、この緩めはどの owner decision にも覆われていない。生成器は AddChart の後に structural op を普通に引くので、
  structural 系の chart ケースでは decision 4 の判定が実質なくなる。
- 固定テスト `a_structural_op_after_a_chart_sheet_differs_in_the_chart_part_only` は、自身の手順（書き戻しなし）では
  両側の chart が**完全に同じ**で `keys` が空のため `all(...)` が空真になる。差を固定していない。
- 修正案: `chart_then_structural` の分岐を消し、`chart_output_allowance` の Base 参照を構造 op で逆写像する
  （`Pair::model` の id → Base 位置、または `c:f` を struct_log の逆順でずらす）。sheet 名の rename 対応と同じ場所。
  固定テストは seed の手順（書き戻し → chart → `delete_cols`）にし、差が idx 0 の 1 点だけであることと、`ptCount` を
  変えた / 点の値を変えた出力が拒否されることを確かめる。逆写像で解けない形（点の参照先が削除された等）が出たら、
  そのときだけ `#[ignore]` の再現テストに残して PR 本文に書く。

### m1（Minor）: add_table over an array result cell の許容は対で限定されているが、原因までは限定していない
- `known_table_refusal_difference` は「AddTable、逐次 `ArrayResultCell`、Journal `TableRange("cell not empty")`」の
  対だけを通し、続く `state_of_journal == before`（Err ⇒ 無変更）は残っている。固定テスト
  `add_table_over_a_stripped_array_result_cell_is_the_known_difference` が対と否定例 2 つを固定している。良い。
- ただし「R3 が剥がしを遅らせた stale キャッシュのせい」かどうかは見ていないので、Journal が本当に余分な非空セルを持つ
  バグも、範囲に配列結果セルがあればこの対に化ける。§4.5 は逐次の拒否を基準にしており、これは既知の製品差（#302 Q3）。
  issue として起票し、ADR の note に既知差として書くこと（PR 本文だけでは追跡されない）。

### m2（Minor）: dimension 条項はシート op 1 つでケース全体が緩む（seed d33b92a1）— main と同じで退行ではない
- `p_dimension` の最後の条項は `structural_ops || !loosened_sheets.is_empty()` で緩む。main では sheet op が
  `structural_ops = true` にしていたので、緩さは main と同じ（#270 round 1 m3 の未完了部分）。
- 原因を確かめた: Position に `add_table(H7:J9)`、その後 `rename Sheet1→Extra2`。rename の前は `j.tracked_differs()` が
  3 件（H7:J7 の見出し）、rename の後は 0 件。`journal_side_record` は barrier op の書いたセルを `tracked` から取るので、
  sheet op（epoch 境界）で消えると `differing` が空になる。Journal の出力（`dimension A1:J8`）は正しい。
  ハーネスの穴で製品ではない。修正案: barrier の対象セルを append 時に Pair 側で記録し、条項の緩めを `loosened_sheets.contains(i)` に絞る。

### m3（Minor）: POI seed df70edb3 が記録されていない
- 完全な seed が PR にもリポジトリにも無いので再現できない。この PR は `poi.rs` にも fullCalc / style seed の述語にも
  触れておらず、POI ケースは sheet op・barrier・chart を引かない（`loosened_sheets` 空、`structural_ops` は main と同じ）ので、
  挙動を変えることはない。同じ型は #319（seed 4a4a6a1d、main で再現）として追跡済み。seed 全体を #319 か #322 に貼ること。

### n1（nit）: `the_prefix_comparison_at_the_step_sees_the_stale_cache_mutant` 以外の prefix 比較は `sheet_mutant` 下で既定では走らない
- `prefix_check_under_mutant` で切り替える意図は分かるが、`drive` では `sheet_mutant` があれば常に true になる。コメントに一言。

## 確認したこと
- **oracle 13 の噛みつき**: 既存の固定テスト（6 mutant）に加え、手書き変異 2 つを入れた。
  (a) save 後に `base_counts` を更新しない → `bisimulation_after_a_save`、`…_with_structural_ops`、
  `the_generators_reach_…` が「Base counts differs」で落ちる。
  (b) reopen 後の shadow に古い `graph` を戻す → 上の 3 つと `a_kept_shadow_is_not_a_fresh_open` が落ちる。
  変異なしでは bisim 12 本が通る。どちらも生成ケースで殺される。
- **テスト用フック**: `Graph::dump`、`SharedStrings::poison_lookup` / `lookup_dump`、`SaveMutant` の新しい variant、
  commit.rs の追加ブロックはすべて `#[cfg(test)]`（`SaveMutant` と `is_mutant` も `cfg(test)`）。mutant が `None` のとき、
  追加ブロックは `first_fid` を読むだけで状態を変えない。リリースの挙動は変わらない。
- 他の緩めと締め: hyperlink の sheet-rels 行の `Type` 検査（締め、否定テストあり）。`unrenamed` のトークン置換（締め）。
  across.rs の述語は splice があるケースで飛ばす（PR 本文に明記、妥当）。`chart_output_allowance` の rename 対応は
  名前を位置で zip する。生成器は sheet を追加・削除するのが末尾だけで move を引かないので成り立つ。view.rs の
  `NotAWorksheet` は chart sheet だけを通す。`barrier::mutant_replay_canonical_range_is_killed` は `input_of` の往復で
  release でも殺される。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
