# PR #520 レビュー（Opus, round 1）

対象: impl/0023-u8b1-python-xlsx @ 06a0d75b932a227cd8e530cba9c61362cb33bc08

## 結論（先に）

バインディング側（`xlsx_map.rs` / `workbook.rs`）は §11.1・§11.3・§11.4・§12 に沿っており、
写像の分岐順、座標、`Err ⇒ 無変更`、GIL 解放、`append_rows` の 1 ロック化はプローブで確認できた。
ただし owner 回答の項目 5（`write_range` の線形より遅い挙動）を測ったところ、release ビルドでも
セル数の 2 乗で伸び、原因は **ooxml-xlsx の Journal 書き込み経路**（バインディングの変換ではない）だった。
ADR §5.7 の「範囲の大きさに比例する」前提に反するため Major とする。converged: no（Major 1）。

## 前ラウンドの解消状況

初回のため無し。

## 計測（項目 5）

release wheel（`maturin build --release`）で新規ブックに 10 列の数値を書く。

| セル数 | `write_range` | `write_cells`（別の行へ同数） | `to_bytes` |
| --- | --- | --- | --- |
| 5,000 | 0.081 s | 0.119 s | 0.087 s |
| 10,000 | 0.247 s | 0.486 s | 0.236 s |
| 20,000 | 1.181 s | 2.326 s | 0.659 s |
| 40,000 | 4.818 s | 9.012 s | 1.971 s |
| 80,000 | 約 19.7 s | — | — |

倍にすると約 4 倍で、2 乗で伸びている。同じ入力を Rust で直接呼んだ結果（release、使い捨ての統合テスト。コミットしていない）:

| セル数 | 逐次 `Workbook::write_cells` | 逐次 `write_changed_cells` | `Journal::write_changed_cells` | 同、2 回目（既存 n セルの下へ n セル） | `Journal::write_cells` |
| --- | --- | --- | --- | --- | --- |
| 5,000 | 28 ms | 28 ms | 94 ms | 142 ms | 78 ms |
| 10,000 | 40 ms | 44 ms | 273 ms | 518 ms | 264 ms |
| 20,000 | 84 ms | 88 ms | 1.23 s | 2.45 s | 1.19 s |
| 40,000 | 166 ms | 175 ms | 4.95 s | 9.58 s | 5.18 s |

逐次 API は線形、Journal は事前 drop の無い `write_cells` でも 2 乗。よってバインディングの変換（`rows_arg`）や
§6.2 の事前 drop（`reads_equal`）が原因ではない。

## Findings

### M1（Major）: Journal の範囲書き込みがセル数の 2 乗で遅い（`write_range` / `write_cells` / `append_rows` が 2 万セルで秒単位）

- 根拠: 上の計測。gdb で SIGALRM ごとにスタックを取ると、次の 2 系統に分かれた（いずれも
  `crates/ooxml-xlsx`、この PR の差分外）。
  1. `src/journal/mod.rs` の線形探索が 3 か所、1 op の中でセルごとに回る。
     - `accept_decided`: `fresh.iter().any(|(k, _)| *k == key)`（スナップショット対象の重複判定）
     - `keys_of` の `Op::WriteCells`: `seen.contains(&(*row, *col))` と `cells.iter().rfind(...)`
     この 3 か所を `HashSet` / `HashMap` に置き換える使い捨てパッチで、40,000 セルの 1 回目は
     4.95 s → 1.31 s になった（まだ線形ではない）。
  2. 残りは `worksheet.rs` の `plan_target` → `stored_extent`。`dimension/@ref` が範囲の境界でないとき
     （`Journal::new()` のシートは `<dimension ref="A1"/>`）、セルを 1 つ計画するたびに `stored_extent` が
     シートの索引を全走査する。上のパッチ後の 2 回目（40,000 + 40,000）の標本 14 個中 13 個が
     `stored_extent`（`plan_with_headers_clearing` 経由と `apply_with_headers` → `apply_steps` 経由の両方）。
     このため既存セル数にも比例し、2 回目は 5.8 s のまま。逐次 `Workbook` は同じ入力で線形なので、
     Journal の shadow 上での計画・適用でだけこの枝に毎セル入っている。
- 影響: RPA の典型（数万行の `write_range` / `append_rows`）で秒〜数十秒。`run` は GIL を外しているので
  ほかの Python スレッドは止まらないが、同じハンドルの呼び出しはその間すべて待たされる。
- 修正案: ooxml-xlsx 側で (1) の 3 か所をハッシュに替え、(2) は 1 op の計画中に `stored_extent` を 1 回だけ
  求めて使い回す（または shadow の dimension を op ごとに範囲へ更新する）。`Journal::write_changed_cells` の
  10k→40k が線形に近いことを確かめる計測テスト（`#[ignore]` か bench）を付ける。修正は #520 の差分外なので、
  ooxml-xlsx の別 PR（#507 の Journal dimension 周り、#491 と同じファイルに触る点に注意）を先に入れ、
  #520 はそれを取り込んで再計測する形がよい。

### m1（Minor）: 経過時間書式のセルに `timedelta` の上限を超える値があると、読み取り全体が `OverflowError`

- 根拠: `[h]:mm` 書式（`timedelta` を書いて付いた書式）のセルに `1e10` を書いて開き直すと、
  `read_cell` も `read_range(0, "A1:A3")` も `OverflowError: Python int too large to convert to C int`。
  `xlsx_map.rs` の `ReadValue::Duration` が `timedelta(0, 0, 0, ms)` を作るため（`timedelta` は 999,999,999 日まで）。
  有効なファイルの 1 セルで範囲の読み取りが丸ごと失敗し、例外も §11.3 の `ValueError` 系でない。
- 修正案: `timedelta` に入らない `Duration` は `float`（日数）で返す（Rust が範囲外の日付を `Number` に落とすのと同じ扱い）。テストを 1 つ。

### m2（Minor）: Python 側の変換失敗の一部が `OverflowError`（§11.3 は `TypeError` / `ValueError`）

- 根拠: `write_cells(0, [((2**70, 1), 1)])` → `OverflowError`（`one_based` の `i64` 抽出）。
  `insert_rows(0, 1, -1)` → `OverflowError`（`count: u32`）。`OverflowError` は `ValueError` の派生ではない。
- 修正案: 座標は `i64` 抽出の失敗を `ValueError` に包む。`count` は `i64` で受けて負なら `ValueError`。

### m3（Minor）: シートを位置（`int`）で渡したときの例外の `sheet` 属性が `None`

- 根拠: `SheetArg::label()` は `Index` で `None` を返し、`run(..., sheet.label(), ...)` に渡る。
  たとえば `write_cells(0, [("A1", float("nan"))])` の `InvalidInputError.sheet` は `None`。
  §11.3 は「呼び出しにシートがあれば `sheet`」。`NoSuchSheet` の文言も `no sheet "#1"` で、0 始まりの位置だと読み取りにくい。
- 修正案: ロック内で解決したシート名を結果と一緒に返し、例外の注釈に使う（解決できなかったときだけ `None`）。

### n1（nit）: `time(23, 59, 59, 999500)` は丸めで 0:00 に折り返す

- `test_oracle4_microseconds_round_to_milliseconds` が意図として固定しているので挙動は可。U8b-1 note に一言あるとよい
  （`datetime` は翌日へ繰り上がり、`time` は 0:00 に折り返す）。

## 確認したこと（問題なし）

- 書き込みの分岐順: `None` は書かない（`write_range` も `write_cells` もセルを作らない）、`CLEAR` → `ClearValue`、
  `bool` は `int` より先（`True` が `True` で戻る）、`int`/`float`、`str` は `"=1+1"` でも文字列、`Formula`、`CellError`、
  `datetime` は `date` より先。tz 付き `datetime`/`time` と負の `timedelta` は `ValueError`、`bytes`/`list` は `TypeError`、
  NaN/inf は Rust の `InvalidNumber`。`datetime(2020,12,31,23,59,59,999500)` と `999999` は翌年 1 月 1 日 0:00 に繰り上がる。
- 読み取り: 整数値は `int`（2^53 ちょうどまで、`-0.0` は `0`）、`Error` は `CellError`、時刻書式で 1 以上の値は
  `datetime`（M8）、1904 系はテストあり。シリアル 60 は Rust が `Number` に落とす。
- 座標: 行・列 0 や負は `ValueError`、上限超えは `InvalidInputError`（`OutOfRange`/`InvalidReference`）、`bool` は `TypeError`。
  シート `int` は `sheet_names()` の 0 始まり（負は `ValueError`、範囲外は `NotFoundError`）、名前は大文字小文字を同一視。
  `"A:C"`/`"3:5"` は開いた軸だけ格納範囲に切り詰め、空シートは `[]`（`header=True` は `([], [])`）。
- `Err ⇒ 無変更`: 重複書き込み、途中の行の変換失敗、行が `str`、NaN、`append_rows` の列あふれ、生成器の途中例外、
  不正な範囲の `clear`、`count=0`、シート操作の各拒否、`resolve_name` の `NoSuchName` で `to_bytes()` が入力と一致。
- §11.1: すべての Rust 呼び出しが `handles::run`（`py.detach` 内でロック）を通り、引数は先に所有値へ変換、結果は所有値。
  `append_rows` は `first_free_row` と書き込みを 1 つのクロージャで実行。
- `read_range(formulas="formula")` の `Formula`、`"both"` の組、`read_formula`、`header=True` の形。
- pytest（release wheel、`-m "not fault_injection"`）: 217 passed, 2 skipped。CI の Python binding（ubuntu / windows）は緑。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）
