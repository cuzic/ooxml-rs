# ADR-0039 レビュー（Opus, round 1）

対象: `plan/openpyxl-compat-adr` @ `d3c5b49fcd369ecdf868977ebd9ec28fc19b4f4b`（PR #731, draft 1）

## 結論（先に）

方針（import swap、pure-Python のプロキシ、openpyxl 3.1.5 を基準、fail-closed）は妥当。
openpyxl の file:line の引用はすべて 3.1.5 の実物と一致した。ただし、§3–§5 が「既存の Rust 経路でそのまま
upstream と同じになる」としている箇所の多くが、実際の Rust の挙動と合わない。Font のフィールド欠落、日付の既定書式、
`append` の行位置、構造編集後の Cell プロキシ。ハーネスはその差を見落とすか、全ケースを fail にする作りになっている。
§2 の ADR-0023 §11.1 改定は、Python 側に持つ状態についてスレッドの規則を書いていない。P2 はすでに main に入っている。
**converged: no**（Blocker 0 / Major 7）。

## 前ラウンドの解消状況

round 1 のため無し。

## 確認した前提（問題なし）

- openpyxl 3.1.5（`_constants.py` `__version__ = "3.1.5"`）で、ADR が引く行番号を全部確かめた。`writer/excel.py`
  L53/L279、`worksheet.py` L110/112/179/185/220/275/405/594/605/625/641/689/717–760/771、`cell.py`
  L176–203/250/260、`proxy.py` L27–30/49、`styleable.py` L20–40、`fonts.py` L69、`reader/excel.py` L316、
  `workbook.py` L184/277/373。いずれも一致。
- エラーコード: upstream の `ERROR_CODES`（`cell.py` L46）は Rust `setters.rs` `error_value` の部分集合
  （Rust だけが `#GETTING_DATA` を持つ）。compat 側で upstream の一覧で判定すれば `CellError` の書き込みは通る。
- `None` → `CLEAR`: `CellWrite::ClearValue` は値と数式を消し、スタイルを残す。空セルは作らない（ADR-0023 §11.4 m3）。
  upstream の `cell.value = None` と見た目は同じ（相違点は m5）。
- 共有数式の子セルは `read_range` で翻訳される（`read_range.rs` L656–679）。`FormulaUnavailable` になるのは
  master が無い場合、翻訳できない場合、census が不完全な場合だけ。

## Findings

### M1（Major）: openpyxl のスタイル値は「フィールドの欠落」を持つが、Rust の `Font` と `FormatRead` はそれを表せない（書き込み・読み取りの両方）

- 根拠（書き込み）: §4 は「`None` のフィールドは XML に出さず、継承もしない」と書く。upstream で
  `ws["A1"].font = Font(bold=True)` を保存すると `<font><b val="1"/></font>` になり、name も sz も無い
  （プローブで確認。読み戻すと `font.name is None`、`font.sz is None`）。一方 Rust の `Font` は
  `name: String` と `size: FontSize` が必須で（`registry/format.rs` L178–206）、名前が空なら
  `InvalidFormat("empty font name")` で拒否する（同 L531）。そのため M1 でいちばん使われる
  `Font(bold=True)` は、拒否すれば §4 の fail-closed 規則でスタイル機能が実質使えず、既定値（Calibri 11）で
  埋めればハーネスの font 比較が全件 fail になる。どちらの場合も §4 の記述どおりにはならない。
- 根拠（読み取り）: G-R1 は `format_of_style` → `FormatRead` を返す。`FormatRead` は xf 全体が表現可能か
  どうかの二択で（`registry/read.rs` L17–32）、`xfId` が 0 以外なら `NotExpressible` になる（L439–440）。
  name や sz を持たない font も同じ扱いになる（L227）。Excel の「桁区切り」「通貨」「見出し」などのセルスタイルや
  openpyxl の NamedStyle を使ったセルでは、`cell.number_format`、`cell.font`、`is_date` のどれも読めない。
  decision 2 が M1 に入れた「number formats」の読み取りが、よくあるファイルで成り立たない。
  `DeclaredFont`（L96–106）は欠落を記録できるが、G-R1 はそれを使っていない。
- 修正案: グループごとの読み取りを §7 に足す（number format code は常に返す。font は `DeclaredFont` 相当で欠落を返す）。
  欠落フィールドを持つ font の書き込み経路（`DeclaredFont` の書き込み版）を gap として足すか、既定値で埋めて
  known difference にするかを owner に聞く（Q-A）。

### M2（Major）: 日付の既定書式と「既に日付書式なら残す」の規則が upstream と異なる。§3 は逆のことを書いている

- 根拠: §3 は「Rust の write は既にこれを行う（`EnsureDate`）」としている。実際の値は次のとおり。
  - upstream（`cell.py` L35–39, L189–191、プローブで確認）: `datetime` → `yyyy-mm-dd h:mm:ss`、
    `date` → `yyyy-mm-dd`、`time` → `h:mm:ss`、`timedelta` → `[hh]:mm:ss`。現在の書式が**何らかの**日付書式なら残す。
  - Rust（`registry/styles.rs` L1417–1442）: `DateTime` → 組み込み 22（`m/d/yy h:mm`。秒が表示されない）、
    `Date` → 14（`mm-dd-yy`）、`Time` → 21、`Duration` → 46（`[h]:mm:ss`）。書式を残すのは、現在の書式が
    **同じ種類**の日付書式のときだけ（`date_kind(id, code) == Some(kind)`）。例えば書式が `yyyy-mm-dd` のセルに
    `datetime` を書くと、upstream は書式を残し、Rust は 22 に変える。
- そのため、日付を書くケースはどれも §9 の `number_format` 比較で fail になる。decision 4 は「既定値は openpyxl に
  従う」と決めており、これは data loss の話ではないので known difference に入れる対象でもない。
- 修正案: compat は upstream の `is_date_format` と `get_time_format` で判定し、書式を明示して書く
  （値と書式を 1 回の呼び出しで書く。`DateTimeWithFormat` 相当を §7 に gap として足す）。
  `EnsureDate` に頼る記述は消す。受け入れ条件に、4 つの型それぞれについて、書式なしのセルと別種の日付書式を持つセルへ
  書くケースを足す。

### M3（Major）: `ws.append` と `max_row` の対応づけが upstream の意味と合わず、追記する行がずれる

- 根拠: upstream の `append` は `_current_row + 1` に書く。`_current_row` には、スタイルだけを持つ空セルと、
  **読んだだけで作られたセル**が含まれる。プローブで確認した:
  - 新規ブックで `ws["A1"]=1` の後に `ws["C10"].value` を読むだけで、`max_row` は 10 になり、
    `append` は 11 行目に書く。
  - A1 に値、A5 にスタイルだけを持つファイルを読み込み `append` すると A6 に書く。
  一方、native の `append_rows` は `first_free_row(..., UsedRange::Values)` を固定で使う
  （`bindings/python/src/workbook.rs` L271）。2 つ目の例では A2 に書き、upstream と違う行に、エラーも出さずに
  書き込む。罫線付きの空行を用意した帳票テンプレートへの追記は、RPA でよくある使い方。
  §5 の `max_row` は `used_range(stored)` で、読み取りでセルが作られる分は数えない。
- 修正案: `append` の行は compat が決める。Stored 範囲の末尾と、プロキシが触った最大行の大きいほうを使い、
  `write_cells` で書く。読み取りでセルが作られる挙動は再現しない。代わりにプロキシが触った範囲を記録して
  `max_row` と `append` に反映させるか、known difference に書く。どちらにするかを決め、境界ケースとして
  corpus の `own/` に入れる。

### M4（Major）: 構造編集の後も、古い Cell プロキシが別のセルに黙って書き込む（fail-closed に反する）

- 根拠: §2 は、Cell プロキシは `(worksheet, row, column)` を持ち、`insert_rows` の後は同じ座標にある
  別の内容を指す、と書いて known difference にしている。`c = ws["A5"]; ws.insert_rows(1); c.value = x` は、
  upstream では移動した元のセル（A6）に書き、compat ではエラーを出さずに A5 に書く。これは rubric の
  「`Ok` での黙った誤り」にあたる。§6 の「approximate しない」にも、decision 4 の「ooxml-rs の意味が勝つのは
  データ損失や古い参照を防ぐ場合」にも当てはまらない。ここではむしろ compat が意図と違う位置にデータを置く。
- 修正案（owner 判断 Q-B）: (A) Workbook プロキシが生きている Cell プロキシをシート単位の弱参照で持ち、
  構造編集の後に座標をずらす（upstream と同じ挙動）。(B) シートごとに構造編集の世代を持ち、古いプロキシへの
  アクセスは `RefusedError("binding", "StaleCell")` にする。(C) 現状どおり known difference。
  (A) か (B) を推す。

### M5（Major）: §11.1 の改定が、Python 側の可変状態に関するスレッド規則を欠いている

- 根拠: ADR-0023 §11.1 の保証は「各呼び出しは owned な引数でロックを取り、owned な結果を返す」ことにあり、
  Python 側に状態が無いことが前提だった（L861–862）。§2 はプロキシに次の状態を持たせる: シートプロキシの
  キャッシュ（名前がキー）、プロキシが持つ現在のシート名、dead フラグ、世代カウンタ、prefetch した値。
  しかし、これらを更新する順序もロックも定めていない。
  - 世代の順序: prefetch に付ける世代を読み取り呼び出しの**後**に取ると、別スレッドの書き込みが
    `read_range` とカウンタ読み出しの間に入ったとき、古い値が新しい世代の値として残る。正しい規則は
    「読み取り前に世代を取って結果に付ける。世代は変更呼び出しが返った後に進める」。どちらも書かれていない。
  - 複合操作: `ws.title = new` は native の rename と、プロキシの名前更新の 2 段になる。その間に別スレッドが
    同じプロキシを使うと、古い名前で呼び出す（`NotFound`、または同名で作られた別シートへの書き込み）。
  - ADR-0023 L827 は free-threaded ビルドに触れている。`+= 1` や dict のキャッシュが GIL に頼っていることも
    書かれていない。
  - 受け入れ条件に、スレッドと世代のテスト（ADR-0023 oracle 12 相当）が無い。
- 修正案: §2 に「Workbook プロキシは `threading.Lock` を 1 つ持つ。Python 側の状態の更新と、
  native 呼び出しから状態更新までの複合操作はそのロックの中で行う。native 呼び出しはロックの外でもよいが、
  その場合は上の世代の順序に従う」と書く。2 スレッドで読み書きを混ぜるテストを受け入れ条件に足す。

### M6（Major）: ハーネスが読み取り API を比べず、`data_only=True` の比較は既存ファイルを使うケースで必ず fail になる

- 根拠:
  - §9 は**出力ファイル**だけを比べる。`cell.value`、`number_format`、`font`、`max_row`、`iter_rows`、
    `merged_cells.ranges` の**スクリプト内での読み取り**結果は、書き込みに影響しない限り比べない。ドキュメントの
    例やデータ処理のスクリプトの多くは読んで print するだけなので、M1、M3、`FormulaUnavailable` などの読み取りの
    差は pass のまま通る。受け入れ条件 5 は、読み取り API が壊れていても満たせる。
  - upstream は `data_only=False` で読んで保存すると、キャッシュ値をすべて捨てる。`reference/fixtures/xlsx/.../
    shared_formulas.xlsx` で確認した: A2 の元のキャッシュは `ProductionOrderConfirmation`、openpyxl で保存した後は
    `None`。compat はキャッシュを残す（ADR-0001）ので、数式を含む fixture を読むケースは `data_only=True` の比較で
    必ず fail になる。
- 修正案: 各ケースが読み取り結果をログに出す小さな helper（`record(label, value)` → JSON）を用意し、
  2 回の実行でログが一致することを比較の対象に足す。`data_only=True` の比較は、新規ブックのケースだけで行うか、
  「upstream 側の値が `None` で、compat 側の値が入力のキャッシュと同じ」場合を規則として認める
  （ケースごとに known-differences に書かない）。

### M7（Major）: P2 はすでに main にある。§4、§7、decision 6、受け入れ条件 2 の前提が古く、P2 に渡す xf index を読む手段も gap 一覧に無い

- 根拠: §4 は「Journal は今日、それを拒否する（`Unsupported { op }`）ので P2 を先に入れる」と書く。実際には
  `journal/mod.rs` L555–586 が、Base の数以上の `StyleIndex(i)` を `CellCall::StyleXf` に変換して受け付けており
  （コミット `805fa448` "journal: P2 wiring"）、ADR-0024 §13.2（L2577）も「main への追加: P1 と P2」と書いている。
  decision 6 の順序（「P2 を先に」）と受け入れ条件 2 の「P2 lands」は、すでに終わった作業を前提にしている。
  さらに §4 の手順（最初のセルの xf を 1 回決め、その index を残りのセルに付ける）には、**セルの xf index を
  読む**呼び出しが要るが、§7 に無い（`set_font` は index を返さず、G-R1 は index ごとに重複を除いた書式しか返さない）。
- 修正案: P2 は済んでいると書き直し、decision 6 の順序については owner の確認を取り直す（Q-C）。
  `style_index(sheet, cell)` の読み取り（または、style patch が作った xf index を返す形）を §7 に足す。
  S1 の「P2 が入ってから」の項目は、すぐに測れる。

### m1（Minor）: G-W1 の alignment と protection には Journal の op が無い

- 根拠: `CellCall` にあるのは `NumFormat`/`Font`/`Fill`/`Border`/`Format`/`StyleIndex` で
  （`journal/op.rs` L466–471）、`AlignmentOnly`/`ProtectionOnly` は逐次 API にしか無い（`setters.rs` L568、L573）。
  `Format` は full 種別で、設定しないグループを既定値に戻す（ADR-0024 L3367）。そのため alignment の変更には使えない。
  「既存の `pub(crate)` op の薄い公開」「Part A の op は oracle 1 に既にある」は、alignment には当てはまらない。
- 修正案: G-W1 を「alignment（と protection）の新しい Part A op。oracle 1 の追加を含む」と分けて書く。

### m2（Minor）: G-R3 に hidden の読み取りと列範囲の形が無い

- 根拠: §5 は `column_dimensions[c].hidden` と `row_dimensions[r].hidden` を M1 に入れているが、G-R3 は
  `column_widths`/`row_heights` だけを読む。`<col min="3" max="5">` は upstream ではキー `C` の 1 項目
  （`min=3, max=5`）として読まれる（プローブで確認）。`column_dimensions["D"]` をどう扱うかと、G-R3 が返す形
  （範囲か列ごとか）が書かれていない。
- 修正案: G-R3 を `(first, last, width, hidden, custom)` の範囲の列にし、範囲の途中の列にアクセスしたときの
  挙動を known difference か own ケースで決める。`outline_level`/`group()` は Unsupported と明記する。

### m3（Minor）: `FormulaUnavailable` のときキャッシュ値を返すのは §6 の「approximate しない」と矛盾する。ArrayFormula も書かれていない

- 根拠: §3 は、数式テキストが取れないセルで `data_only=False` のときキャッシュ値を返す。スクリプトがその値を別の
  セルへコピーすると、数式がエラーも出さずに値に変わる。upstream は配列数式セルの `.value` に `ArrayFormula`
  オブジェクトを返すが、compat は `str` を返す。
- 修正案: Unavailable のときは `UnsupportedFeatureError`（または `RefusedError`）にする。ArrayFormula は
  unsupported か known difference と明記する。

### m4（Minor）: `read_only=True` の扱いが upstream と違う

- 根拠: upstream の `ReadOnlyWorksheet` には `merged_cells`/`column_dimensions` が無く（AttributeError）、
  `save` は `TypeError("Workbook is read-only")` を出す（プローブで確認）。§6 は「同じプロキシ。書き込みだけ
  AttributeError」で、`save` の扱いを決めていない。
- 修正案: `save` は upstream に合わせて `TypeError` にする。属性が多いのは superset として許す、と明記する。

### m5（Minor）: known differences に挙がっていない差がある

- `Workbook()` の既定シート名: upstream は `"Sheet"`、`Journal::new` は `Workbook::new()` 由来の名前
  （`"Sheet1"`）。`create_sheet()` の自動命名（`Sheet1`, `Sheet2`…）や `copy_worksheet` の
  `"<title> Copy"` を compat 側で再現すると明記する。
- `unmerge_cells` は upstream では覆われていたセルを削除する（スタイルも消える。`worksheet.py` L636–638）。
  Rust の `Unmerge` は残す。
- upstream は制御文字を `IllegalCharacterError` で拒否するが、Rust は `_xHHHH_` で書く。2^53 を超える `int` は
  upstream ではそのまま書かれ、compat では f64 になる。負の `timedelta` は upstream なら書けるが、Rust は拒否する。
  `ws.title =` は Rust だと参照を書き換える。
- upstream が受け付けて Rust が拒否するもの（`SharedFormulaMaster`、`ArrayResultCell`、重なる merge）が
  `RefusedError` になるとき、ハーネスでは fail として数える、と明記する。
- 修正案: §2 の known-differences の初期一覧に加える。

### m6（Minor）: ハーネスで、未対応のサブモジュールの import をどう分類するかが決まっていない

- 根拠: ケースが `from openpyxl.chart import BarChart` を書くと、shim は `ModuleNotFoundError` を出し、
  `UnsupportedFeatureError` にならない。§9 はそれを fail として数える。
- 修正案: shim は upstream の公開サブモジュールの一覧を持ち、M1 に無いものは、属性にアクセスすると
  `UnsupportedFeatureError` を出すモジュールとして返す。

### m7（Minor）: 「mixing を拒否する」は言い過ぎ。file-like オブジェクトの扱いが無い

- 根拠: `wb._native` が private であるのは慣習にすぎず、拒否ではない。upstream の `load_workbook(BytesIO)` と
  `wb.save(BytesIO)` はウェブアプリでよく使われるが、§1 と §5 に無い（native には `from_bytes`/`to_bytes` がある）。
- 修正案: 「native ハンドルを compat に渡す経路を用意しない。`_native` を外から使うのは未定義」と書き直す。
  file-like オブジェクトは `from_bytes`/`to_bytes` に対応づける。

### m8（Minor）: S1 で、読んで書くループを測っていない

- 根拠: `for row in ws.iter_rows(): row[2].value = row[0].value * 2` では、1 回目の書き込みで世代が進み、
  そのあとの読み取りはすべて 1 セルずつの `read_range` になる。§8 が測るのは書き込みだけと読み取りだけで、
  openpyxl でいちばん多いこの形を測っていない。
- 修正案: S1 に 10,000 行の読んで書くループを足す。世代を無効にする範囲をシート単位、または書き込んだ
  セル単位に狭める案と比べる。

## Owner への質問（レビューでは決めない）

- **Q-A（M1）**: `Font(bold=True)` のように name や sz が無い font を、(A) Rust 側で欠落を表せるようにして upstream と同じに書く
  （gap 追加）、(B) workbook の既定 font で埋め、known difference にする、(C) 拒否する、のどれにするか。
- **Q-B（M4）**: 構造編集の後の Cell プロキシを、(A) 座標をずらして追従させる、(B) stale として拒否する、
  (C) 現状どおり known difference にする、のどれにするか。
- **Q-C（M7）**: P2 が済んでいるので、decision 6 の「style 部分は gap 作業の後」という順序を保つか、
  G-W1 と G-R の後すぐに style 部分を始めてよいか。

## 判定

converged: no（Blocker 0 / Major 7 / Minor 8 / nit 0）
