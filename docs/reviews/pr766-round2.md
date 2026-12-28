# PR #766 レビュー（Opus, round 2）

対象: impl/opx-c1 @ 594180de3b6f85150c156e1130070813dd23be73

## 結論（先に）
round 1 の M1–M5、m1、m3、n1 は 594180de で直っている。`append` の transaction は、拒否を native の journal の巻き戻しに任せていて、`_touch` も成功の後に移った。RLock との順序も問題ない（下記）。
`known-differences.toml` は compat の値を path ごとに固定する形式になり、harness は固定値と厳密に（`2` と `2.0` も区別して）比べる。変異が入れば値が変わるか新しい path が出るので、`fail` になる。
新しい Blocker/Major は無い。Minor 3 件と nit 1 件は follow-up でよい。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`move_sheet` は `m = n-1; p<0 ? max(0, p+m) : min(p, m)` で、upstream の `del` と `list.insert` に一致する。`test_move_sheet_matches_upstream_over_many_offsets` が 3 枚 × offset −6..6 を upstream と比べ、c37 も同じ範囲を harness で比べる。
- M2: 解消。`_own` が `isinstance(Worksheet)` と `_wb is self` を確かめる。Worksheet を受け取る入口（`index`、`remove`、`copy_worksheet`（upstream と同じ文言）、`move_sheet`（名前で渡したときも `self[...]` の後に通る）、`active =`、`__delitem__`（`self[key]` 経由））はすべて通る。ほかの submodule に、Worksheet を受け取る API は無い。`test_foreign_worksheets_are_refused_unchanged` がバイト一致を確かめている。c38 の既知の違い（upstream は空の "Sheet Copy" を残してから raise する）も正しい。
- M3: 解消。`_bind` は transaction の前に全値を検査し、`write_cells` と `write_date`（`_number_format` の `unsupported` も含む）は `wb._native.transaction()` の中で走る。拒否されると `handles::end(failed=true)` が journal を entry seq まで戻し、元の例外がそのまま伝わる（`__exit__` は `False` を返す）。`_touch` と `_current_row` は成功の後に進む。テストは、平文の値の後に日付が拒否される 2 例で、バイト一致・`max_row`・次の `append` の行を確かめている。
- M4: lead の決定どおりに解消。`save` は `_data_only` なら、ファイルにもストリームにも書く前に `UnsupportedFeatureError` を出す（テストで `sink` が空と確かめている）。c34 と c35 を追加。
- M5: 解消。全エントリが `expect` で compat の値を固定し、`covered()` は `same(..., strict=True)` で比べる。固定していない path は `fail` になる。c02、c31、c33 は例外のクラス名を記録して固定している。
- m1: 解消。record の比較は strict（int と float を区別する）。c20 と c36 は既知の違いとして固定した。
- m2: lead が別に扱う。
- m3: 機構は解消した（`TOUCHED_SHEETS` に無いシートの part は、バイト一致を求める）。ただし、下の m6 を参照。
- m4: G-R6/G-W7 の PR を待つ。assert は upstream の結果 1 つになった。
- n1: 解消（`{value}` の文言、read-only の `copy_worksheet` は `ValueError`、`is_date` は 1 回のロックで読む）。

## 壊しにいった点（問題なし）
- **append と transaction**: compat 層の入口はどれも、先に `_state_lock`（RLock）を取ってから native を呼ぶ。そのため、transaction の `begin` が別のスレッドの transaction を待つのは、利用者が `_native` を直接使ったときだけである。どの順序でロックを取っても、デッドロックは起きない。呼び出し側がすでに native の transaction を開いている場合（`_native` は非公開）、`__enter__` は書き込みの前に `RuntimeError`（入れ子は不可）を出すので、変更は残らない。巻き戻しが失敗した場合は、元の例外を cause に付けた Err になり、`_touch` は呼ばれない。generator は transaction の前に `list()` されるので、利用者のコードは transaction の中で走らない。
- **save と to_bytes**: `run_commit` は transaction の中では拒否するが、`append` は transaction の中でこれらを呼ばない。
- **固定値の形式**: c12 と c23 で挿入数を 1 ずらすと、固定した値が変わるか、固定していない path が出るので `fail` になる（round 1 の変異は、構造上もう隠れない）。c39 で M3 が戻ると、A2 は `"next"` ではなく `1` になり、`fail` になる。`<absent>` と `{ "$null" = true }` は、`diff()` が出す表現と一致する。
- 同じファイルに触る open PR は無い。CI はこの head で走っている（レビューの時点では pending）。

## Findings

### m5（Minor）: c39 が例外のクラスを記録しない
- 根拠: `c39_append_refused_date.py` は `except Exception` で `"refused"` を記録する。c02、c31、c33 はクラス名を記録して固定しているが、c39 は層のバグ（`TypeError`、入れ子の transaction による `RuntimeError` など）で拒否されても `known` になる。保存結果は変わらないので、挙動の誤りは隠れない。隠れるのは拒否の理由だけ。
- 修正案: `type(e).__name__` を記録し、`"InvalidInputError"` を固定する。

### m6（Minor）: m3 の「触らないシートの part は一致」が、どのケースでも試されていない
- 根拠: fixture を使うケースは c19、c23、c24 の 3 つで、どれも 1 枚だけのシートの `poi/70005-countifs.xlsx` を使う。そのシートは `TOUCHED_SHEETS` にあるので、新しい検査が比べるシートの part は 0 個である。`sheet_parts` の対応付けが誤っていても（相対パスの `Target` の扱いなど）、気づけない。`LOCAL_FILES`（`workbook.xml`、`styles.xml`、`sharedStrings.xml` など）を全ケースで除外するのは、値やシートの編集で正当に変わる part なので、許容できる範囲である。
- 修正案: 2 枚以上のシートがある fixture で、1 枚だけを編集するケースを 1 つ足す。

### m7（Minor）: harness が `path` の glob エントリをまだ受け付ける
- 根拠: `covered()` は、`expect` が無いエントリを `fnmatch` で照合する（旧形式）。toml の先頭のコメントは「glob は使わない」と書いているが、harness はそれを強制しない。`path = "*"` を書き戻すと、round 1 の M5 がそのまま戻る。
- 修正案: `expect` が無いエントリは、読み込みのときにエラーにする。

### n2（nit）: 古くなった `expect` を報告しない
- compat が upstream に一致するようになって差分が消えても、そのエントリは黙って残る。`--check` で、使われなかった path を警告すると、表が古くならない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）
