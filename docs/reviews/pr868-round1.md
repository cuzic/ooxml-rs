# PR #868 レビュー（Opus, round 1）

対象: impl/opx-m2-a-write @ ba0c3c8f7c7753f6db28623898b0dc5eefc96c36

## 結論（先に）
`plan_array_formula` の切り出しは拒否の順序と種類を変えていない。R3 の `content_seed_rect`、`dimension_cells`、`Fast.eligible = false` も note (c) どおり。
ただし、結果セルに元からある定数の扱いが note (c) と ADR-0039 § 10 の記述と違う（M1）。Open question 3 は「自己参照の配列だけ」ではなく、
**配列の入力を先に書いてから配列を書く**という普通の openpyxl の使い方でも起きる。oracle 1 の生成器はこの経路を一度も引かない。
もう 1 つ、`data_only=True` での `ArrayFormula` の書き込みが § 10 の拒否をすり抜ける（M2）。PR は main と衝突しているので CI が走っていない。
**converged: no**（Blocker 0 / Major 2 / Minor 3 / nit 1）。

## 前ラウンドの解消状況
初回。

## 確認できたこと（指摘なし）
- (1) `plan_array_formula`（`dynamic.rs` L178–199）: `formula_cache` は呼ぶ側で先に計算され、`check_editable` → `implicit_references` → `range.last` の範囲検査 → anchor の検査 → `=` の除去、の順は元の `set_array_formula_with_result` と同じ。
  動的配列の経路は `op` を分解して元の値を使い直すだけ。Journal の受理（`journal/mod.rs` L786–800）とテストの `plan_targets` も同じ関数を通る。
- (2) `content_seed_rect`（`edit.rs` L1655–1664）: 配列 anchor への値・式の書き込みは `ArrayAnchor` で拒否される（`edit.rs` L1083–1087）。そのため、最終 census で配列 anchor になっている content seed は、この session の配列書き込みから来たものだけになる。
  動的配列は census 上の範囲が anchor 1 セル（`edit.rs` L2058）なので、#845 の範囲に手を出していない。構造操作の後も最終 census の範囲を使うので正しい。
- (3) `dimension_cells`（`journal/commit.rs` L678–699）: log の `ArrayFormula` で、`differs` か `carried` のものだけを対象にしている。スタイルだけの変更は入らない。
- (4) R1 は `content_style_same` で skip しない。R2 は anchor の再書き込みが拒否されるので起きない。
  `one_cell_call = false`（`journal/mod.rs` L1041）を外す変異を手で入れたが、array/truncat/oracle1 の 150 件は全部通った（下の m3）。
  配列 op を truncate で切ってから結果セルに書くプローブは、変異ありでも fresh と同じ bytes になった。
- (7) 公開メソッドの拒否（`public.rs` の 2 テスト）と `Pair` の拒否 4 種は、どちらも log と bytes が変わらないことを確かめている。
  `ArraySeedCellOnly` と `DimensionIgnoresArrayRange` は固定ケースで落ちる。

## Findings

### M1（Major）: 結果セルの定数は「sequential のまま残る」とは限らない。入力を先に書くと Journal は消す。note (c)・§ 10・Open question 3 の説明が実挙動と違う
- 根拠（プローブ。コミットしていない）: Base は `G1 = E2*2`（`<v>14</v>`）と `E2 = 7`（定数）。
  1. `B1 = 1`、`B2 = 2` を書き、続けて `set_array_formula(E1, "B1:B3*2", E1:E3)` を書く（自己参照なし）。
     sequential は `<c r="E2"><v>7</v></c>` を残す。Journal の保存は `<c r="E2"></c>` で、定数が消える。`Pair::finish` は通る。
  2. `SUM(E2:E3)`（自己参照）と `G1+1`（G1 を経由した循環）でも同じ差が出る。
  - 仕組み: R3 は最終 census で、seed（B1, B2）の dependent として新しい anchor E1 を見つけ、その結果範囲の `<v>` を strip する。
    sequential は B1/B2 を書いた時点では anchor がまだ census に無いので、strip しない。順序を逆にして入力を後から書けば sequential も strip する（history independence の範囲）。
    同じ規則が正規化読み取り（`would_strip`）にも効く。c77 で A2 が `None` と読めるのはこれが理由で、PR が書く「anchor に cache が無い結果セルを Journal が mask する」からではない。
  - 実際に、同じ Python の書き込みが入力の有無で結果を変える。
    `test_openpyxl_compat_aw.py` L41 の `test_constant_in_a_result_cell_stays_as_its_cached_result`（B1:B2 を書かない）は 7 を読み、保存後も 7 が残る。
    c77（B1, B2 を先に書く）の `known-differences.toml` L313 以降は、読み取りも保存後の `A2|v` も `<absent>` になっている。
  - 文書の誤り: ADR-0024 L1698–1699「constants already in the result cells stay as the sequential call leaves them (they read as the array's cached results …)」は、入力を先に書いた場合には成り立たない。
    ADR-0039 § 10 の c77 の行（L611）「stay in the file but read as empty」は、c77 では値がファイルから消えるので誤り。理由欄の「the Journal masks a result cell whose anchor has no cache」も実際の理由と違う。
    toml の reason も同じ誤り。
  - oracle 1 がこれを見ない理由: 生成器の配列の式（`oracle1.rs` L552 の `"X1:X3+1"`、`"1+1"`、`"1+"`）は、生成器が書くセル（`Where::Grid` は A–H 列）を一度も読まない。
    そのため「session で入力が変わった新しい配列」の経路（R3 の strip、`would_strip` の読み取り）を oracle 1 は一度も引かない。
    P は cache を比べないので、引いても P では見つからず、述語だけが頼りになる（m1）。
- 修正案（どちらかを Claude/owner が決める）:
  - (a) 推奨。挙動はこのままにする。R3 から見れば、入力が変わった配列の結果セルの値は古い cache なので、strip は安全側になる。
    そのうえで、ADR-0024 note (c) の文を「結果セルの定数は、この session で配列の入力（または配列自身の範囲）が変わらない限り残り、cache として読まれる。変わったときは保存と正規化読み取りが strip する（入力を配列より先に書いた場合、sequential は残すが Journal は消す。history independence の帰結）」に直す。
    ADR-0039 § 10 の c77 の行と toml の reason を「入力を先に書いたので strip され、ファイルからも消える」に直す。
    入力を書かない場合（7 が残る）と書く場合（消える）の 2 つの Python テストで固定する。PR の Open question 3 も「自己参照だけ」ではなく書き直す。
  - (b) sequential に揃える。新しい anchor 自身を、その配列の書き込みより前の seed の walk から外す。これは R3 の規則の追加になるので note が要り、(a) より大きい。
  - どちらの場合も、oracle 1 の生成器に Grid を読む配列の式（例 `"A1:A3*2"`、`"SUM(B1:C2)"`）を加える。

### M2（Major）: `data_only=True` のブックで `ArrayFormula` の書き込みが § 10 の拒否をすり抜ける
- 根拠: `_core.py` L188–195 の `ArrayFormula` の分岐は、`wb._check_formula(v)`（L675–677: `data_only` での式の書き込みを `UnsupportedFeatureError` にする）より前で `return` する。
  ADR-0039 § 10 L595 は「Formula written after `load_workbook(data_only=True)` → `UnsupportedFeatureError`, nothing changed」としている。
  `ArrayFormula` は書き込みが通り、そのセルを読むと cached value（anchor に cache が無いので `None`）が返る。upstream は `ArrayFormula` を返す。`Ok` のまま読み取りが違う。
- 修正案: 分岐の先頭で `if wb._data_only: raise unsupported("writing a formula to a data_only workbook")` とする（`_check_formula` と同じ文言）。
  bytes が変わらないことを確かめる pytest を 1 件加える。

### m1（Minor）: cache 述語の `new_member` の除外が Journal 側にも効き、Journal の strip 漏れを隠す
- 根拠: `predicates.rs` L1268 以降の `new_member` は、half1、`cache/own`、dependent の違反（L1369）の 3 つから、新しく結果セルになった定数を外す。
  これは M1 の sequential 側（入力が変わっても 7 を残す）を通すための除外で、両方の side に効く。
  そのため「Journal が新しい配列の結果セルを strip しない」変異は、M1 の生成器の穴と合わせて見つからない。
- 修正案: 除外を sequential 側の record だけに限る（`SideRecord` に side の区別を持たせる）。M1 の (a) を選んだら、Journal 側では除外しない。

### m2（Minor）: 公開メソッドの検査順が sequential と違う
- 根拠: `Journal::set_array_formula`（`public.rs` L708–719）は、anchor の検査を `resolve(sheet)` と `check_editable` より前に行う。
  sheet が無い場合や編集できないブックでも、anchor が違えば `InvalidArgument` を返す。sequential は sheet の解決 → `check_editable` → … → anchor の順。
  oracle 1 は `OpKind` を直接使うので、この差を見ない。bytes は変わらない。
- 修正案: 公開メソッドの前置き検査を消して `plan_array_formula` に任せるか、`resolve` の後に移す。消す場合は、`rows`/`cols` の引き算が負にならないように `range.first == at` の検査だけを残す。

### m3（Minor）: `Fast.eligible = false` の分岐を落とす変異が生き残る
- 根拠: `journal/mod.rs` L1041 を `true` にしても、ooxml-xlsx の `array`/`truncat`/`oracle1` の lib テスト 150 件は全部通った。
  配列 op そのものを切る truncate のプローブも、fresh と同じ bytes になった。今の実装では等価な変異かもしれない。
  `truncate_fast` の restore が census を作り直すことに頼っているが、それを固定するテストが無い。
- 修正案: 配列 op を切る truncate の固定ケースを加え、結果セルへの後の書き込みが通ることと bytes が fresh と同じことを確かめる。
  等価な変異なら、テストかコメントにそう書く（note は `Fast.eligible = false` を要求しているので、分岐は残す）。

### n1（nit）: テストにデバッグ出力が残っている
- 根拠: `journal/tests/array_write.rs` L93–97 の `chart_cache_stays_masked_after_an_array_write` に `eprintln!` が 2 つと、結果を見ない `let r =` がある。
- 修正案: 期待する結果を `assert!` で確かめるか、削る。

## 手続き
- PR は main と衝突している（`_native.pyi`、`bindings/python/src/workbook.rs`、`known-differences.toml`、`journal/public.rs`、ADR-0039、`docs/compat/openpyxl.md`。#849 N が先に入った）。そのため CI が 1 本も走っていない。
  修正と合わせて main を取り込み（Codex）、python ジョブを含めて CI を緑にすること。
- 手元のプローブ（コミットしていない）: 結果セルの定数 3 ケース、`one_cell_call` の変異、配列 op を切る truncate。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 3 / nit 1）
