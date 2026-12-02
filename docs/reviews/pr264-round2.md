# PR #264 レビュー（Opus, round 2）

対象: core/xlsx-ej-c3c @ a0949bedb00900f10ea64178941d9b7d54dc10b0

## 結論（先に）
round 1 の指摘はすべて直った。構造エントリに seq が付き、strip-later の規則に入った。キャッシュ付きの書き込みと構造操作をさまざまに組み合わせた 37 通りで、`finish_calc_with` の出力が逐次実行とバイト単位で一致した。どのケースでも、全セルについて `would_strip` と `pending_strips` が一致した。
既定ポリシーの出力は main と同じだった（fixture 63 冊で 1,894 ケースのハッシュが一致）。main 取り込み時の手での衝突解消も正しい。
ただし、main が #261（J2a）で進んだため、PR はまた衝突している（ADR の文書だけ）。CI はまだ一度も走っていない。手元で現在の main と試しにマージすると、xlsx の全テストと clippy は通った。
converged: yes（Blocker 0 / Major 0）。条件として、マージ前に main を取り込み、CI が全緑になること（m1）。

## 前ラウンドの解消状況
- M1（キャッシュ付き書き込みの後の構造 strip）: 解消。`structural: &[(usize, CellIndex, u64)]` になり、`structural_hit_cells` で求めたセルが `strip_later` に入る。`finish_calc_with`、`pending_strips`、`would_strip` は同じ `calc_strip_deps` を使う。下のプローブで、両方の順序とも逐次実行のバイトと一致した。
- M2（main との衝突と CI）: 手での衝突解消は正しい。ただし、新たな衝突が出ていて CI もまだ走っていない（m1 に格下げして引き継ぐ）。`git show --remerge-diff` で確かめた内容:
  - `calc_strip_deps`: main 側の「content seed が無ければ content walk をしない」（`content_deps`）を残し、そこに `structural_deps` を union している。正しい。
  - `add_sheet_part`: 入口で `structural_calc = None`、終わりで `record_structural`。chartsheet の分岐も、`return` をやめて `?` で抜けたあと記録まで進む。`Err` のときは記録が残らない。
  - ADR: C3c の note と J1g の note を両方残し、操作一覧に `add_chart_sheet` を加えた。
- m1（Deferred で sst を読まない）: 解消。`edit_grid` は `planned_shared_refs != 0` のとき `shared_strings_active()` を呼ぶ。`invalidate` は捨てる `Change` に `stage_shared_string_count` を流して検証する。`a_broken_shared_string_part_refuses_under_both_policies` が `Err ⇒ byte-identical` を確かめている。`KeepStaleCaches` と `validate_strips` の組み合わせ（shadow）でも同じように読む。これは `validate_strips` の意図（`StripDependentCaches` と拒否を揃える）どおり。
- m2（2 枚目のシート）: 解消。`OPS` に `OnSecond` の行・列操作が 4 つ入った。
- n1: 解消。`take_structural_calc` の doc と ADR note (g) に書かれた。

## Findings

### m1（Minor）: main とまた衝突していて（ADR の文書だけ）、CI が一度も走っていない
- 根拠: `gh pr view 264` は `mergeable: CONFLICTING`、`gh pr checks 264` は「no checks reported」。round 2 の取り込み（d4c562cf）の後に、main に #261（J2a, 179fae37）が入った。衝突するのは `docs/adr/0024-xlsx-edit-journal.md` の post-acceptance notes の末尾だけで、C3c の note と J2a の note が同じ場所に追記されている。
  手元で 179fae37 と試しにマージし、ADR を両方残して解いた。その状態で `cargo clippy -p ooxml-xlsx --all-targets --all-features -D warnings` は clean だった。`cargo test -p ooxml-xlsx --all-features` も通った（lib 683 件と、結合テスト・example・doctest の 51 バイナリ）。`journal::tests::structural`（J2a）と `structural_calc` の 34 件も通った。
  J2a の shadow は `Deferred` に `validate_strips` を加えた構成だが、この PR が `Deferred` の構造操作に足した plan（と、それによる拒否）で J2a のテストは落ちなかった。
- 修正案: Codex が main を取り込み、ADR の 2 つの note を両方残す。マージは CI 全緑を確かめてから（merge-pr の手順）。
  #263（J2h）はこの PR に積み上がっているので、マージ後に付け替える。

### m2（Minor）: `add_chart_sheet` の記録にテストが無い
- 根拠: `structural_calc_tests.rs` の `OPS` に `add_chart_sheet` が無い。round 1 の M2 で記録の対象にしたが、テストでは確かめられていない。
  挙動は正しい。プローブで、`E1 = SUM(B:C!A1)`（キャッシュ付き、seq 1）の後に `add_chart_sheet(.., 2)` を実行した。記録は `strips [(0,E1)]`、`needs_full_calc true`、`removes_calc_chain false` で、`finish_calc_with` 後の出力は逐次実行と一致した。逆の順序（chart sheet を先に足す）は `strips []` で、これも一致した。
- 修正案: `Op::AddChartSheet(p)` を sweep に加えるか、3-D 参照の固定ケースを 1 つ加える。

## 確認したこと（指摘なし）

### strip-later 規則のプローブ（37 通り。コミットはしていない）
`structural_calc_tests.rs` の中に一時的なハーネスを置いた。各ステップを、逐次（`StripDependentCaches`）の本と `Deferred` の本に同じ順で適用する。
書き込みは現在の座標で `(seq, cached)` として持ち、構造操作のたびに `Op::map` で写す（消えたセルは落とす）。構造エントリは `(sheet, cell, 操作の seq)` で持ち、後の構造操作でも写す。
最後に、`all_cells` と書き込んだセルの全部について `would_strip == pending_strips.contains` を確かめ、`finish_calc_with` のバイトを逐次と比べた。すべて一致した。

| 形 | ケース |
| --- | --- |
| キャッシュ付き数式 ↔ 同じシートの行・列操作（両方の順序） | insert_rows、insert_cols、delete_rows、delete_cols |
| 別シートを参照する数式 ↔ 行操作（両方の順序） | 2 枚目のシートの数式が Sheet1 を参照するもの、Sheet1 の数式が 2 枚目のシートを参照するもの、無関係なシートへの操作 |
| 構造操作 2 回とキャッシュ付き書き込み | ir→write→ir（strip される）、ir→write→無関係な ir（残る）、write→ir→write→ir2 |
| strip されたセルへの後の書き込み | 再びキャッシュ付きで書く（残る）、`clear_value`、`set_number`、その行を `delete_rows` で消す |
| 配列数式（H2:I3）と共有数式（K1:K3） | 構造操作の前と後の両方、別シートからの参照も |
| シート操作 | add_sheet、move_sheet、rename_sheet、参照先のシートを delete、rename の後の書き込み、3-D 参照への add_sheet と add_chart_sheet |
| 内容の seed との組み合わせ | write→A1 を変更→ir、ir→write→A2 を変更、write→ir→A2 を変更→再書き込み |

変異で、このハーネスが違いを見分けることを確かめた:
- 構造 hit を strip-later に入れない（`&& false`）: 13 ケースが落ちた。
- 構造 hit をいつも strip-later に入れる（`|| true`）: 後で再びキャッシュ付きで書く 3 ケースが落ちた。

PR に入った固定ケース（`a_cached_write_before/after_the_structural_op…`）は、この 2 つの変異のそれぞれで落ちる形になっている。

### 既定ポリシーの不変性（round 1 の sweep を新しい head でやり直した）
`reference/fixtures/xlsx` の 63 冊を、Strip と KeepStale の両方で開いた。各シートに 11 種類の操作（4 つの行・列操作をそれぞれ 2 形、add_sheet、move_sheet、rename_sheet、delete_sheet、セル書き込み）を当てた。
`d4c562cf`（この PR が取り込んだ main）とこの PR の head の出力ハッシュまたはエラー文字列は、1,894 件すべて一致した。OK は 1,434 件で、異なる結果は 873 通りあった。

### その他
- `structural_hits` は `seqs`（キャッシュ付きセルの seq）が空のときは計算しない。計算するのは strip-later 判定のときだけで、`would_strip` の cone による絞り込みとも矛盾しない（除外は cone 内のセルについてしか使われない）。
- 他の open PR: #263 はこの PR に積み上がっている。#262（chart の既定値）と #196（docx の ADR）は、この PR のファイルに触れていない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）。ただし、マージは main を取り込んで CI が全緑になってから（m1）。
