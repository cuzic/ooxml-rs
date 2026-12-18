# PR #627 レビュー（Opus, round 1）

対象: impl/xlsx-journal-names @ 85a416af26489f4297bae2d466337d8ed8989ee8

## 結論（先に）

Blocker と Major は見つからなかった。名前の op と印刷範囲の op は epoch を閉じ、記録を seq で保存し、
ID で記録した scope を replay で今の位置に戻す。どれも ADR-0031 §3 のとおり。truncate（全カットの点）、
fault からの recover、`read_range` のマスク、no-op、拒否をプローブで確かめ、すべて逐次側か never-failed twin と一致した。
`set_autofilter` を epoch を閉じる class に移した判断は Q5 (A) どおりで、#626 の再現が固定ケースになっている。
指摘は Minor 4 件と nit 2 件で、どれも follow-up でよい。**converged: yes**。

## 前ラウンドの解消状況

round 1 なので該当なし。

## 確かめたこと（プローブはコミットしていない）

- **古いキャッシュ（重点 1）**:
  - round 9 M1 の形で、書き戻しの後の `Journal::read_range` は `C4` を `Blank`（キャッシュがマスクされている）で返す。
    名前を定義し直した直後も同じで、逐次の `Workbook::read_range` と一致する。
  - `refresh_inputs` は `generation` をキーにしていて、`append` は no-op も含めて毎回これを進めるので、記録の追加を見落とさない。
- **truncate・replay**: `[C4=9, 名前の再定義, C4 の書き戻し, A1, 印刷範囲（Sheet2）, A1, set_autofilter, A2]` を全カット点 0..=8 で
  truncate し、プレフィックスだけを流した Journal と比べた。shadow のバイト、`calcs`、`epoch`、`save()`、さらにその後の追記と保存が
  すべて一致した。
- **recover**: 名前の op（大域名、局所名、印刷範囲）に `StructuralApply`/`StructuralRebuild`/`Strip`/`Registry` の fault を入れた。
  `Internal`（seq = n+1）を返し、`broken` にならず、twin と `same` で一致する。同じ op を入れ直すと同じ seq を取る。
- **no-op（重点 2）**: 公開 setter の no-op 判定は stage の有無で決まり、バイトでは判定しない。そのため replay でも同じ判定になる。
  検証の後で返る経路に副作用は無い（`structural_calc` にも触れない）。`an_identical_edit_is_not_logged` が seq・log・epoch・
  snapshot・shadow のバイトを固定している。
- **narrow rebuild（重点 4）**: `commit_with_views` が `docs` のキー（workbook part、フィルタのシート、`invalidate` が strip したシート）を
  `touched` に足すので、恒等写像でも stage されたシートの context と index は読み直される。`verify_narrow` は既定で有効。
  公開 setter の戻り値、エラー、出力バイトは変わらない（`*_staged` の bool を捨てるだけで、rebuild は状態にしか効かない）。
  `read_counts` の `names` 相は、whole rebuild の census と contexts の読み込みが 0 になったことを固定している。理由は PR 本文と合う。
- **#626**: `AutofilterNoEpoch` は main の挙動そのもの（epoch を閉じる 1 行を外すだけ）で、固定ケースがこれを落とす。
  `remove_autofilter` は `_xlnm._FilterDatabase` に触れない（`range.rs` の `remove_autofilter`）ので barrier のままでよい。

## 手書き変異（PR とは別に）

| 変異 | 結果 |
|---|---|
| `accept_names` が `Key::Barrier(seq)` を push しない | **生き残る**（`journal::` 871 件すべて通過）→ m2 |
| `names_input_of` が replay で scope をすべて位置 0 に読む | `a_local_name_and_a_print_reference_follow_their_sheet_through_moves_and_replay` で死ぬ |
| `commit_name_edit` の narrow を逆順の写像にする | `a_name_op_takes_the_narrowed_rebuild_once` で死ぬ |

## Findings

### m1（Minor）: 何も変えない `set_autofilter` も epoch を閉じ、R2 の書き戻しが失われる

- 根拠: `accept_barrier`（`journal/mod.rs` の `filter_epoch && matches!(call, BarrierCall::SetAutofilter)`）は、
  呼び出しが何も stage しなかったとき（`range.rs` の `same_filter && same_name && hidden` で `Ok(())`）も epoch を閉じる。
  プローブでは、`[set_autofilter(A1:A5), C4=9, C4=SUM(MyRange)]` なら `C4` は Base どおり `<v>9</v>` 付きで保存される。
  同じ範囲の `set_autofilter` を 2 つ目と 3 つ目の op の間に挟むと、`<c r="C4"><f>SUM(MyRange)</f></c>` になる。
  逐次側と同じなので oracle 1 は通るが、名前の op で no-op を痕跡なしにした（§2.5）のと扱いが揃っていない。
- 修正案: `set_autofilter` で epoch を閉じるのは、記録がある（`_FilterDatabase` の定義が変わった）か、呼び出しが stage したときに限る。
  あるいは、no-op でも閉じる理由を ADR の note に書く。

### m2（Minor）: 名前の op が `Key::Barrier(seq)` を持つことを確かめるテストが無い

- 根拠: §2.2 は「1 つの seq を `Key::Barrier(seq)` に記録する」と決めている。push を外す変異は `journal::` の全テストを通った。
  barrier の `NoKey` 変異は `barrier_seqs` で落とされるが、名前の op には同じ検査が無い。
  拒否のテストは keys が増えないことしか見ていない。
- 修正案: `names.rs` の固定ケースに `barrier_seqs(&j)` が名前の op の seq を含むことの assert を足し、
  変異（例 `NameNoKey`）で落ちることを確かめる。

### m3（Minor）: oracle 11 が `set_autofilter` も名前の op も引かなくなった

- 根拠: `history.rs` の `barrier_op` は、8 番の枝を `remove_autofilter` に替えたので、9 番と同じ op を 2 倍の重みで引く。
  `history/across.rs` の `aop_s` には、名前の op も `set_autofilter` も無い。そのため、ADR-0031 の Consequences にある
  「書き戻しは P まで比べる」は、ランダム生成ではどちらの op についても確かめられていない（固定ケース 2 つだけ）。
  名前の op はセルを動かさないので、across の noise の位置づけ（Base id → 位置）はそのまま使える。
- 修正案: follow-up で、`across.rs` に `AOp::Names` と `set_autofilter` を足す（P で比べる）。`history.rs` の 8 番の枝は、
  重複させずに別の barrier へ振り替える。

### m4（Minor）: 名前の op の fault 注入テストが無い

- 根拠: `oracle1.rs` の `reachable` は `OpKind::Names(_)` に `vec![]` を返し、`names.rs` にも fault の固定ケースが無い。
  上のプローブ（4 つの段階 × 3 つの op）は通ったので挙動は正しいが、`sheets.rs` の
  `a_fault_in_a_sheet_op_is_undone_by_replay` に当たる回帰テストが無い。
- 修正案: 同じ形の固定ケースを `names.rs` に足す。

### n1（nit）: 「rebuild 無し」の assert は narrowed rebuild しか数えていない

- `a_refused_name_op_changes_nothing` と `an_identical_edit_is_not_logged` は `NARROWED` を比べている。
  これは narrowed のときにしか増えないので、whole rebuild が走っても見逃す。`read_counts` か whole rebuild の数も比べるとよい。

### n2（nit）: PR 本文の「#626 を閉じる」は closing keyword になっていない

- `Closes #626` と書かないと、マージしても Issue は自動では閉じない。本文に足すか、マージの手順で手で閉じる。

## 範囲外の観察（この PR の指摘ではない）

- `Worksheet::set_print_references` は `invalidate` を呼ばない。そのため `ROWS(_xlnm.Print_Area)` のような数式のキャッシュは、
  逐次の `Workbook` でも古いまま残る（main からの挙動）。Journal は epoch を閉じて逐次側と一致するので、oracle の差にはならない。
  直すなら別の Issue にする。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 2）
