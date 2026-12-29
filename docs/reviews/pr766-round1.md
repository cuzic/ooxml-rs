# PR #766 レビュー（Opus, round 1）

対象: impl/opx-c1 @ fab305d9d15e3bd24e8ee852236ea705d92edb57

## 結論（先に）
proxy の基本設計（`RLock` を状態確認から native の戻りまで持つ、書いたセルごとの prefetch 無効化、`StaleCell`、rename 後の名前解決、§6 の `__slots__`/`__getattr__`）は ADR と #764 の note に合っている。
ただし、`Ok` のまま黙って結果が違う経路が 4 つある。`move_sheet` の位置計算、別の Workbook の Worksheet を渡したとき（`remove` は自分の同名シートを消す）、`append` の途中拒否で半端に書く、`data_only=True` の意味の違い（未記録）。
加えて、harness の `path = "*"` が構造編集とリネームのケースの差分をすべて隠している。挿入行数を 1 つずらす変異を入れても、c12 と c23 は `known` のままである。
converged: no（Blocker 0 / Major 5）。

## 前ラウンドの解消状況
- 初回。

## Findings

### M1（Major）: `move_sheet` が `% len` で位置を折り返し、upstream と違う順序に黙って並べる
- 根拠: `_core.py` L655 `(names.index(...) + offset) % len(names)`。upstream（`workbook/workbook.py` L220–229）は `del` の後に `list.insert(idx + offset)` で、範囲外は端に寄せ、負の値は `n-1` 要素のリストに対する負の添字になる。プローブ（`Sheet, B, C` の 3 枚）の結果:
  - `move_sheet("C", 1)`: upstream `[Sheet, B, C]`、compat `[C, Sheet, B]`
  - `move_sheet("Sheet", 3)`: upstream `[B, C, Sheet]`、compat `[Sheet, B, C]`
  - `move_sheet("Sheet", -1)`: upstream `[B, Sheet, C]`、compat `[B, C, Sheet]`
  - `("B", 5)` と `("B", -5)` も違う。

  c16 の `offset=-1` は折り返さない位置なので一致し、このずれを検出しない。
- 修正案: upstream と同じ計算にする（`m = n - 1; p = idx + offset; p = max(0, p + m) if p < 0 else min(p, m)`）。上の 5 例を corpus か pytest に足す。

### M2（Major）: 別の Workbook の Worksheet を渡すと、自分の同名シートに作用する（`remove` はそのシートを消す）
- 根拠: `remove`、`copy_worksheet`、`index`、`move_sheet`、`active =` は `worksheet._name` だけを使い、`worksheet._wb is self` を確かめない。プローブの結果:
  - `b.remove(a.active)`: upstream は `ValueError: <Worksheet "Sheet"> is not in list`。compat は **b の "Sheet"（値あり）を削除**して成功する（データ消失）。
  - `b.copy_worksheet(a.active)`: upstream は `ValueError: Cannot copy between worksheets from different workbooks`。compat は b の "Sheet" の内容（`"from b"`）で "Sheet Copy" を作って成功する。
  - `b.index(a.active)`: upstream は `ValueError`。compat は `0` を返す。

  ブックの間でシートをコピーしようとするのはよくある誤用で、どちらのブックにも既定の "Sheet" があるため、同名のシートはほぼ必ず存在する。
- 修正案: これらの入口で `worksheet._wb is not self` なら、upstream と同じ `ValueError` を出す（拒否なので変更なし）。`Err ⇒ byte-identical` のテストを付ける。

### M3（Major）: `ws.append` が途中で拒否されると、先に書いた値が残る（`Err ⇒ byte-identical` 違反）
- 根拠: `_core.py` L380–385 は、日付以外を 1 回の `write_cells` で書いてから、日付を 1 つずつ `write_date` で書く。日付が拒否されたとき（1899-12-31 より前、負の `timedelta`。どちらも PR が既知として認めている拒否）、それより前の値は書き込まれたまま残る。プローブ: `ws.append([1, date(1800,1,1)])` は `InvalidInputError` を出し、保存結果は直前と**一致しない**（`A2 = 1` が残る）。`[1, timedelta(hours=-1)]` も同じで、`ValueError` の後に `A1 = 1` が残る。`_touch` も書き込みの前に呼ばれるので、`max_row` も進む。`test_layer_refusals_change_nothing` はこの経路を試していない。
- 修正案: 書き込みを `wb._native.transaction()` で囲み、拒否されたら巻き戻す（`_touch` は成功の後に呼ぶ）。または、日付の範囲を書く前に検査する。上の 2 例を `Err ⇒ byte-identical` のテストにする。

### M4（Major）: `data_only=True` の意味が upstream と黙って違い、既知の違いにも corpus にも無い
- 根拠: upstream の `data_only` は読み込みのときだけの変換で、メモリ上のセルは書いた値を返し、保存では数式が無くなる。compat は「読み取りがキャッシュ値を返すモード」として実装している（`_read_native` L281）。プローブ（`poi/70005-countifs.xlsx`）の結果:
  - `load_workbook(p, data_only=True)` の後に `ws["Z1"] = "=1+1"` を書き、`(value, data_type)` を読む: upstream は `('=1+1', 'f')`、compat は `(None, 'n')`。数式を書いたばかりのセルが空として読まれる。
  - `data_only=True` で読み込んでそのまま保存する（「数式を値に固定する」よく知られた使い方）: 出力の数式セルは upstream が 0、compat が 4。

  後者は owner 決定 4（数式を落とさない）で正当化できる可能性があるが、その場合も決定 4 は `known-differences.toml` への記録（upstream の file:line 付き）を求めている。前者は読み取りが黙って誤る。
- 修正案: (a) このセッションで数式を書いたセルは、`data_only` でも `"=" + text` と `"f"` を返す（または、読み取りを `UnsupportedFeatureError` にする）。(b) 保存で数式が残る点を `known-differences.toml` と ADR § 10 に記録し、corpus ケースを足す（owner の確認が要るなら Open questions に書く）。

### M5（Major）: harness の `path = "*"` が、構造編集・リネーム・拒否のケースのすべての差分を `known` にする
- 根拠: `known-differences.toml` の c12、c13、c23 は `path = "*"` である（c31 と c33 も同じ）。この 3 件のエントリを外して harness を `-v` で回すと、実際の差分は、数式セルの `v`（c12: 8 件、c13: 2 件、c23: 4 件）、それに対応する `record`、c23 の `heights|1,2,3,5` だけだった。ところが `*` は、値・`data_type`・`number_format`・シート名・active・merge のどの差分も覆う。手で変異を入れて確かめた: `_structural` で native に `n + 1` を渡すと（挿入・削除する行や列の数がずれる）、c10 は fail になるが、c12 と c23 は `known` のままである。`insert_rows`/`insert_cols` を harness で比べているのはこの 2 件だけなので、行や列の挿入の誤りを harness は検出できない。c02（`*A4*`）、c31、c33 は `except Exception` で例外の型名を記録するので、期待と違う例外（層のバグによる `TypeError` など）が出ても `known` になる。
- 修正案: 上の実際の差分のパスを列挙する（例: `formulas|Data|cells|A1|v`、`record|*|D1`、`formulas|Sheet1|heights|*`）。c31/c33/c02 は glob を `record|*|write` と `*|A1|*`（c02 は `record|*|A4 write` と `*|A4|*`）に絞る。さらに、期待する例外のクラス名をケース側で確かめる（違えば raise する）。

### m1（Minor）: 書いた `float` が整数値だと `int` で読み戻され、harness の `same()` はこの違いを見逃す
- 根拠: `ws["A2"] = 2.0; repr(ws["A2"].value)`: upstream は `'2.0'`、compat は `'2'`。`ws.values` も `(2,)`。`harness.py` の `same()` は `int` と `float` を等しいとみなすので、record の比較でこの違いが見えない。`str()` や f-string で値を出力するスクリプトでは結果が変わる。
- 修正案: 層かケースで型を比べる（`same()` で `int` と `float` を区別し、保存後の読み戻しのときだけ同一視する）。直せないなら既知の違いとして記録する。

### m2（Minor）: ADR § 10 と #764 の note が実装と合っていない（作者の Open questions 1–3、c16）
- 根拠と判定:
  - (1) `"==x"`: owner は、拒否を既知の違いとして受け入れる判断である。`known-differences.toml` の c02 の理由（refused, `InvalidInputError`）は正直に書かれていて、拒否が変更なしであることもテスト（`test_formula_keeps_one_equals_stripped_and_double_equals_is_refused_unchanged`）が確かめている。ただし、#764 の note は「C1 が `"==x"` を通すテストで固定し、c02 の違いは消える」と書いていて、実装と逆である。
  - (2) 日付の読み戻しが number format で型付けされる点: 既知の違いとして受け入れてよい（glob `record|*|v??` は値の記録だけに絞れている）。§ 10 に行が無い。
  - (3) 拒否の例外クラス: どちらも大きな音で失敗し、変更も残さないので、既知の違いとして受け入れてよい。ただし § 10 は `RefusedError`/`DateOutOfRange` と書いていて、実際（`InvalidInputError`/`ValueError`）と違う。
  - c16: G-W7 が入るまでは、新しいブックでシートを操作すると、保存される `activeTab` がシートに追従する。§ 5 の note は「`Workbook()` では先頭のシートで正しい」と書いていて、保存時の食い違いに触れていない。
- 修正案: ADR-0039 に post-acceptance note を足す（`"==x"` の拒否、日付の型、例外クラス、G-W7 が入るまでの `activeTab`）。または PR 本文に記録し、follow-up の ADR 更新に回す。

### m3（Minor）: locality の検査が `xl/worksheets/` 全体を除いている
- 根拠: `harness.py` の `LOCAL_PARTS` は、すべてのシートの part と `workbook.xml`/`styles.xml` を検査から外している。そのため、スクリプトが触っていないシートが壊れても検出しない。ADR § 9 は「スクリプトが触らなかった part」と書いている。
- 修正案: ケースが触るシートをメタデータ（例: `TOUCHED_SHEETS`）で宣言し、それ以外のシートの part は bytes で比べる。

### m4（Minor）: G-R6/G-W7 向けのコードが、まだ存在しない API の推測で書かれ、テストも弱い
- 根拠: `active_sheet()` の戻り値（`str` か `int` か）と `set_active_sheet(int)` は推測である。setter には upstream の「visible でないシートは `ValueError`」が無い。`test_active_index_survives_sheet_ops_as_upstream` の `wb.active is wb.worksheets[1] or wb.active is wb.worksheets[0]` は、どちらの結果でも通る（upstream では `worksheets[1]` しかありえない）。今は skip されていて、このコードは動いていない。
- 修正案: gap が入る PR で実装する。残すなら、assert を upstream の結果 1 つにし、hidden のチェックを足す。

### n1（nit）: メッセージと例外クラスの細かな違い
- `IllegalCharacterError` の文言が `{value!r}` になっている（upstream は `{value}`）。read-only の `copy_worksheet` は `ReadOnlyWorkbookException` を出す（upstream は `ValueError("Cannot copy worksheets in read-only or write-only mode")`）。`Cell.is_date` は `data_type` と `number_format` を別々にロックを取って読む。

## 確認したこと（問題なし）
- ロック: `Cell.value`/`number_format` の読み書き、`cell()`、`append`、構造編集、`title =`、シート操作は、どれも `_state_lock` を状態確認から native の戻りまで持っている。`iter_rows` は 1 行ごとに持つ。スレッドのテストは基準 8 の 3 つのシナリオを確かめている。
- prefetch: セルの書き込みと `number_format` の書き込みは、そのセルの値を `finally` で捨てる。構造編集、リネーム、シート操作は全シートの値を捨てる。native の書き込みは他のセルを再計算しない。spy テストが、捨てる単位（セル）を確かめている。
- `_bind`: upstream 3.1.5 の `_bind_value`/`check_string`（L176–203）と、順序（数値→文字列→日付、切り詰め→不正文字→`=`→エラーコード）・正規表現・`ERROR_CODES`・`TIME_FORMATS` が一致している。違うのは numpy 型（大きな音で `ValueError`）と、write-only 互換の `append([Cell])` だけ。`is_date_format` は upstream の `STRIP_RE` と一致し、テストでも比べている。
- `"==x"` は `Formula("==x")` を経て、native が変更なしで拒否する（テストあり）。
- §6: 3 つの proxy は `__slots__` を持ち、`__setattr__` と `__getattr__` が `UnsupportedFeatureError` を出す。属性を勝手に作れない。submodule の一覧は upstream と照合するテストがある。
- CI: harness の step は `fail` があるか、scoreboard が古いと exit 1 になる。手元で c12/c13/c23 のエントリを外すと fail になった（step 自体は落ちうる）。PR の Python（ubuntu）ジョブは緑。
- 同じファイルに触る open PR は無い。

## 判定
converged: no（Blocker 0 / Major 5 / Minor 4 / nit 1）
