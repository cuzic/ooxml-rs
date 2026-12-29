# PR #834 レビュー（Opus, round 1）

対象: docs/adr-0039-m2 @ 5c608d7178a4ece6aa3eca17977fc8c890698846

## 結論（先に）
文書のみの PR。表の事実を `_core.py`・`styles/*.py`・コーパス・Rust と突き合わせた。(a)(d) と、各ケースの「最初の未対応アクセス」は正しい（11 ケースとも）。
ただし u11 と u12 は、対象ユニットが入っても **後ろの行で別の拒否に当たって pass しない**。「37 → 26」は楽観で、実装者が 11 ケースを約束と読むと誤る。
converged: no（Major 2）。

## 前ラウンドの解消状況
初回ラウンド。

## 検証した主張
- (a) 正しい。`cell_styles` は `bindings/python/src/workbook.rs:580` で公開済み。compat の `Cell` は `_guarded` で、`font/fill/border/alignment` の読みは `Cell.<name>` の `UnsupportedFeatureError`（`_core.py:119`）。書きだけが `_STYLE_GROUPS` で配線されている。`cell_styles.rs` は theme/tint/indexed/auto を返す。
- (b) 最初の未対応は表のとおり: u08 `FORMULAE`、u22 `Tokenizer`、u23 `Translator`、u12/u24 `Color`（`styles` の module `__getattr__`）、u11 `Protection`（import 時）、u15 `GradientFill`（import 時）、u14 `col.font =`、u18 `NamedStyle`、u17 `ORIENTATION_LANDSCAPE`、u09 `ArrayFormula`。
- (c) Rust: `protection_from_node`/`gradient_from_node` は `registry/read.rs:382/232` にある。`layout.rs:1501/1528` に `page_setup`/`set_page_setup` があるが、`journal/` と binding には無い（表の「Journal exposure」は正しい）。Journal に protection setter は無い。array formula の書きは `scalar.rs` の `set_array_formula`（セル層）だけで、Journal には無い。`layout.rs:1162/1222` に `set_column_style_index`/`set_row_style_index` があるが Journal 未公開。`Color` は Rust 側に Theme/Indexed/Auto があるが、binding の `color_arg`（`workbook.rs:874`）は rgb 文字列だけ。
- (d) 16 件の `UnsupportedFeatureError` 行は u04,u08,u09,u10,u11,u12,u14,u15,u17,u18,u20,u22,u23,u24,c34,c35 で、37−16=21。M2 の対象 11 件と対象外 5 件（u04,u10,u20,c34,c35）も一致する。

## Findings
### M1（Major）: u11 は Protection ユニット（4）の後も known のまま。「1 件減る」は成り立たない
- 根拠: u11 は「既定値」の例で、`Font(underline='none', bold=False, italic=False, strike=False, vertAlign=None)`、`Border(... diagonal_direction=0, outline=Side, vertical=Side, horizontal=Side)`、`Side(border_style=None, color=…)`、`PatternFill(fill_type=None, start_color=…, end_color=…)` を全部セルに代入する。compat は次で拒否する: `fonts.py` `underline='none'` は `_UNDERLINE` に無く `ValueError`、`b/i/strike=False` は `Font.b=False` で拒否、`borders.py` は `diagonal_direction`・`vertical`・`horizontal` が `is not None` で拒否、色だけの `Side` は `Side colour without a style`、`fills.py` は `PatternFill colours without a patternType`。`Protection` の後（11 行目の import の次）に少なくとも 5 つの別の行が拒否する。
- 修正案: 表の u11 に「further gaps」を書いて「26」から外すか、ユニット 4 の範囲に「既定値の例が通る書き（`'none'`、`False`、色だけの Side/PatternFill、`diagonal_direction`）」を加える（これは Rust の拒否と関わるので、upstream が書く値と native が書ける値を先に決める）。

### M2（Major）: u12 は Color ユニット（3）の後も落ちる。標準の `Font` が不変で `copy()` と属性代入が通らない
- 根拠: u12 の最後は `ft2 = copy(Font(name='Arial', size=14)); ft2.name = "Tahoma"`。compat の `Font` は `__slots__` で `__setattr__` が常に `AttributeError`（`fonts.py:42`）、`__copy__`/`copy()` も無い。`copy.copy` は slot の状態を `setattr` で戻すため `AttributeError`（同じ形のクラスで確認）。upstream の単体 `Font` は可変。`Color` を足すだけでは u12 は pass しない。u24 は `Color(indexed=32)` と `Color(theme=6, tint=0.5)` の生成だけなので `Color` クラスで足りる。
- 修正案: ユニット 3 かユニット 1 に「単体の Font/Fill/Border/Alignment を可変にするか `copy`/`__copy__` を持たせる」を明記し、u12 の見積もりをそれに依存させる（ADR §4 の「不変」と upstream の差は known difference の候補）。

### m1（Minor）: 「u11/u14/u15/u18 は最初の gap の後でスタイルを読む」は誤り
- 根拠: 4 件とも書くだけで、`cell.font` などを読まない（u11 は 54 行目で代入、u14 は `col.font =`/`row.font =`、u15 と u18 も代入）。よってユニット 6（D）の「depends on 1 (reads)」も不要で、書き（`Font` を `<col style>` に結ぶ）にだけ依存する。
- 修正案: 該当文を「M2 のコーパスにスタイルを読むケースは無い」に直し、6 の依存から reads を外す。

### m2（Minor）: ユニット 3 の「Rust needed」と、M2 行の「Rust crate が既に書ける」
- 根拠: u12/u24 は `Color` の生成だけで Rust は要らない。theme/indexed の書きは Rust の `Color` 型にあるが、binding の `color_arg` は rgb 文字列だけなので、「check ... add if missing」ではなく binding の改修が要る。M2 行の「Rust crate が既に書ける」は、protection・page setup・array formula・行列スタイルが Journal 未公開であること、NamedStyle の `cellStyles` 書きが未実装であることと食い違う。
- 修正案: 行の言い方を「Rust の型はあるが Journal/binding が要る」にする。

### m3（Minor）: 「21 件は設計上の差」は言い過ぎ
- 根拠: 数は合うが、c02（`'==x'` を native の式パーサが拒否）は設計ではなく native の制約。21 のうち設計上のものは owner 決定 4・日付範囲・Excel の形・全か無か・atomic save に限る、と言い切れない。
- 修正案: 「21 は known のまま残す差（設計または native の制約）」と書く。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 3 / nit 0）
