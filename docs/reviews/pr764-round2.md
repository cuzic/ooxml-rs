# PR #764 レビュー（Opus, round 2）

対象: docs/adr-0039-s1-note @ a640318f2485729eed1d5f0b37bdcd5bfa042ab5

## 結論（先に）
round 1 の M1, M2, m1, m2, n1 は a640318f で解消した。`Formula(text)` は binding と Journal を通すと upstream と同じ式になる。
ただし新しい G-R6/G-W7 の項にある「With them … there is no known difference」は誤りである。native のシート操作は `activeTab` をシートに追従させる。upstream は添字を固定したまま保持する。このため、`create_sheet(…, 0)`、`move_sheet`、`remove` の後で `wb.active` が別のシートを返す。
converged: no（Blocker 0 / Major 1）。

## 前ラウンドの解消状況
- M1: 解消。binding は `Formula.text` をそのまま `CellWrite::Formula` に渡す（`bindings/python/src/xlsx_map.rs` L280, L329）。Journal は先頭の `=` を 1 つだけ外す（`journal/op.rs` L780/L798, `strip_prefix`）。このため `"=x"` は `Formula("=x")` から式 `x` に、`"==x"` は `Formula("==x")` から式 `=x` になり、upstream と一致する。読み戻しでは `"=" + text` になる。長さ 1 の `"="` は § 3 の条件で文字列のまま残る。§ 10 の行も消えている。
- M2: 一部解消。§ 6 との整合は取れた（setter は常に拒否し、読み込んだブックの getter も拒否する）。`Workbook()` では、ギャップが入るまでの「first sheet」が upstream と一致する。upstream の `_active_sheet_index` は 0 のまま変わらず、シート操作で調整されないからである。G-R6/G-W7 の行も § 7 に入った。ギャップが入った後の記述には、下の M1 が残る。
- m1: 解消（「view 0 があってもなくても」、`with_view` による挿入も記述した）。
- m2: 解消（§ 2 と § 2.1 に参照の note を足した）。
- n1: 解消（スタイルの書き込み、`number_format` を含む）。

## Findings

### M1（Major）: G-R6/G-W7 が入っても、シート操作の後の `wb.active` は upstream と食い違う
- 根拠: upstream 3.1.5 の `move_sheet`（`workbook/workbook.py` L220–229）、`remove`（L232–235）、`_add_sheet` は `_active_sheet_index` を変えない。active は添字で決まる。保存時もその添字を `activeTab` に書く。native の `insert_sheet`/`move_sheet`/`delete_sheet` は `remap_views` で `activeTab` をシートに追従させる（`sheet_ops/mod.rs` L1231 は `i >= pos` なら `+1`、L1378 は移動先へ写像、L2263 は `i > d` なら `-1`）。さらに非表示のシートを避ける（L966–970）。例として、読み込んだブック（`activeTab=0`）で `wb.create_sheet("Summary", 0); wb.active` を考える。upstream は `Summary` を返し、`Summary` を active として保存する。G-R6 をそのまま読むと元の先頭シート（`activeTab=1`）を返す。スクリプトはそこに `Ok` のまま書き込む。これは round 1 の M2 と同じ種類の害で、note はそれを「no known difference」としている。
- 修正案: note に層の規則を足す。層は添字を持つ（読み込み時は G-R6 の値、`Workbook()` では 0）。`create_sheet`/`move_sheet`/`remove`/`copy_worksheet` の後には G-W7 でその添字を書き戻して、upstream の添字の意味を保つ。添字が範囲外になったときの扱いと、非表示シートの扱いも決める。または、この差を § 10 に既知の違いとして書く。どちらかにして、「no known difference」の文言を直す。

### m1（Minor）: `"==x"` の規則が、テストで固定されていない native の挙動に依存している
- 根拠: `ooxml_rs.Formula` の docstring は「text (no `=`)」としている（`_values.py` L10）。先頭の `=` を「ちょうど 1 つ」外すことを固定するテストは Journal にも binding にも無い。`=A1+1` の 1 件だけである（`journal/tests/range_writes.rs` L294）。
- 修正案: compat の実装タスクの受け入れ条件に、`Formula("==x")` が式 `=x` を書くことの Journal テストを入れる。docstring も「先頭の `=` を 1 つ許す」に直す。

## 確認したこと（問題なし）
- binding の書き込みは Journal を通る（`CellWrite::Formula` → `range_writes.rs` L29 `WriteValue::Formula` → `op.rs` L721 → L780）。この間に、`=` を見る別の正規化は無い。
- `Workbook()` で getter を許すのは § 6 に反しない。upstream と同じ値を返すからである。
- CI: Rust job と `changes` は緑。libreoffice は確認の時点で結果がまだ出ていなかった。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）
