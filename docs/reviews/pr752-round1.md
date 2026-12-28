# PR #752 レビュー（Opus, round 1）

対象: impl/opx-gw1b-gw6 @ 47056d5970cb2d90ab5f80f41a672523d5511a52

## 結論（先に）
G-W6 の日付書き込みは、1900 系・1904 系・時刻のみ・経過時間のシリアルが openpyxl 3.1.5 と一致する。`NumFormatOnly` はフォントと配置を残し、拒否はすべて `Err ⇒ byte-identical`。
G-W1b の `set_alignment` は、PR #746 の M1 と同じ形（セルごとに 1 op、拒否で `truncate(entry)`）になっている。そのため呼び出しの途中への `truncate` が受け付けられ、ADR-0024 §10.3 に反する（M1）。
oracle 1 の分類（`skip_twohalf` / `skip_style`）と、ループを 256 から 384 にした変更は妥当。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認した点（指摘なし）
- **シリアル（openpyxl 3.1.5 の `to_excel` と比較、`bin/python -I`）**: プローブは PR head にリンクしたスクラッチの crate。
  - 1900 系の 1899-12-31 / 1900-01-01 / 1900-02-28 / 1900-03-01 / 9999-12-31 が 0 / 1 / 59 / 61 / 2958465 で一致する。
  - 1904 系の `2024-01-02 12:00:00.5` は 43831.500005787035、時刻のみの 06:00 は 0.25 で一致する（`plan_call` と逐次の setter が、どちらも shadow の `date1904()` を読む）。
  - 経過時間 `Elapsed(1234567.25)` と `0.0` も一致する。
- **NumFormatOnly**: A1 に太字、`0.00`、`horizontal="center"` を付けてから `write_date(…, "yyyy-mm-dd")` すると、新しい xf は `numFmtId=164 fontId=1` で配置も残る。
  続けて `set_alignment(vertical=top)` すると、配置のグループだけが置き換わり、numFmt とフォントは残る。中間の xf は残らず、`cellXfs` は 4 個（F12 の内容解決）。
- **replay とログの同等性**: `write_cells`、`insert_rows`、`truncate`（replay の経路）の後に `write_date` と `set_alignment` を続けた Journal は、`insert_rows` を挟まなかった Journal と `to_bytes()` が一致した。
  `apply_seq` は `plan_call` と同じ `NumFormatOnly` / `AlignmentOnly` を使っている。
- **Err ⇒ byte-identical**: 1904 系の 1900-01-01 は `DateOutOfRange` で、バイトは変わらない。空のコード `""` は `InvalidFormat` になる。`"<&>"` を含むコードはエスケープされる。
  空のセル列は `Ok` で、seq は進まない。Rust と Python のテストは、未知のシート、不正な `horizontal`、負または NaN の経過時間、範囲外のセルを見ている。
- **oracle 1**: `DateTimeNumFormat` と `DurationNumFormat` は内容と numFmt を書くので、`DateTime` と同じ二分割（two-half）に入れるのが正しい。`Alignment` は `Font` や `Border` と同じ `skip_style` でよい。
  256 → 384 は決定的な乱数列がずれたための調整で、下限値（`with_guids >= 3` ほか）も、ケースごとの replay の検査も変わっていない。退行を隠すものではない。
- **binding**: 引数の写像だけ。`Alignment` を組み立て、`Val::DateTime` を `DateWrite::DateTime` に、`Val::Duration` を `DateWrite::Elapsed` に写す。検証はすべて Rust 側にある。
  座標は既存の `cell_arg` / `row_arg` / `column_arg`（1-based → 0-based）を使っている。

## Findings

### M1（Major）: `set_alignment` の途中への `truncate` が受け付けられる（PR #746 M1 と同じ。ADR-0024 §10.3）
- 根拠: `each_cell`（`journal/public.rs`）は 1 回の公開呼び出しを、セルごとの `Cell` op に分ける。一方 `call_end` は今も `Some(seq)` を返すだけ（`truncate.rs` L115–117）。
  プローブで `let e = j.current_seq(); j.set_alignment(s1, &[A1, A2, A3], &center)?; j.truncate(e + 1)` を実行すると `Ok(())` になり、A1 だけに配置が残った（`<c r="A1" s="1"/>`）。
  これは公開 doc の「All or nothing」にも、§7.1（R1）の「複数の op を持つ呼び出しは全体としてだけ飛ばす」にも合わない。R1 で途中のセルが飛ばされた場合も、呼び出しは `Ok` のまま一部だけが適用される。
  `write_date` は 1 セル 1 op なので、この問題に当たらない。
- 修正案: PR #746 M1 と同じ決定に従う。(a) `call_end` を本物にして、途中の seq を `TruncateInsideCall` で拒否する。または (b) セルごとに独立した呼び出しと決め、ADR に note を書いて doc を直す。
  #746 の `style_cells` とこの PR の `each_cell` は同じコードなので、直すのは 1 か所にまとめる（m3）。

### m1（Minor）: openpyxl との日付の差が `known-differences` の一覧（ADR-0039 § 10）に無い
- 根拠: 次の 2 つは、どちらも既存の `value_arg` と `ExcelDateTime` の挙動。この PR は G-W6 の経路として使っている。
  - マイクロ秒: openpyxl は `2024-01-02 03:04:05.123456` を 45293.12783707704 と書く。binding はミリ秒に丸めて 45293.12783707176 と書く。
  - 起点より前の日付: openpyxl は 1899-12-30 を 0、1904 系の 1900-01-01 を -1460 と書く。ooxml-rs は `DateOutOfRange` で拒否する。
- 修正案: ADR-0039 § 10 に 2 行を足す（負の `timedelta` の行と同じ扱い）。

### m2（Minor）: 1904 系と、未コミットの op がある場合の一括拒否のテストが無い
- 根拠: Journal のテスト（`journal/tests/`）にも新しいテストにも、`date1904` のブックが無い。`plan_call` の `d.serial(wb.date1904()?)` を `d.serial(false)` にする変異は、どのテストでも落ちない（読んで確認）。
  oracle 1 の Base も 1900 系だけである。また `refusals_leave_the_save_byte_identical` は、何も積んでいない Journal で拒否を起こしている（#746 m2 と同じ穴）。
- 修正案: 1904 系のブックで `write_date` のシリアルを確かめるテストを 1 つ足す。未コミットの `write_cells` と `insert_rows` の後で、途中のセルで拒否される `set_alignment` を呼び、同じ前処理だけの Journal と `to_bytes()` を比べるテストも足す。

### m3（Minor）: #746 の `style_cells` と同じ helper が重複する
- 根拠: #746 の `style_cells` と、この PR の `each_cell` は本体が同一である。どちらも `journal/public.rs` に入るので、後からマージする側で衝突するか、2 つの helper が並ぶ。
  #748 も `oracle1.rs` に触るので、決定的な乱数列がまたずれて、コピーの下限を割る可能性がある。
- 修正案: 後からマージする側で 1 つにまとめる。M1 の修正もその 1 か所で行う。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）
