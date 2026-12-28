# PR #764 レビュー（Opus, round 1）

対象: docs/adr-0039-s1-note @ 5f5e1265fa4c0cc66f27de958a725f2a59ae14c2

## 結論（先に）
S1 の数値、日付の範囲、§ 8 が前もって決めていた判断（書いたセルごとの無効化、バッチ化を M1 に入れない）は出典と合っている。`RLock` への変更も § 2.1 の規則を変えていない。
ただし § 10 に足した 2 行が既存の規則とぶつかる。`"==x"` は層の 1 文字の変更で避けられる差なのに、既知の違いとして固定している（§ 3 と owner 決定 4 に反する）。active sheet は「proxy の中だけで保存しない」としているが、これは § 6 の fail closed に反する。そのうえ読み取りの初期値が `activeTab` を見ないので、`ws = wb.active` が別のシートを返す。
converged: no（Blocker 0 / Major 2）。

## 前ラウンドの解消状況
- 初回。持ち越しの #752 r2 m1（マイクロ秒の丸め、起点より前の日付の拒否が § 10 に無い）は、この PR の 2 行で解消している。#743 r2 m2（freeze のビューの食い違い）は § 5 の note に記録された。ただし条件の書き方が狭い（下の m1）。

## Findings

### M1（Major）: `"==x"` の差は避けられるのに、既知の違いとして固定している
- 根拠: Journal の `Formula` は先頭の `=` を 1 つだけ外す（`journal/op.rs` L780/L798 の `strip_prefix('=')`）。§ 3 の `Formula(text[1:])` に従うと、`"==x"` は `Formula("=x")` になり、さらに `=` が外れて `x` になる。層が `Formula(text)`（`=` を付けたまま）を渡せば、Journal が `=` を 1 つ外す。`"=x"` は `x`、`"==x"` は `=x` になり、どちらも upstream と一致する。§ 3 は「Write follows upstream's `_bind_value`」と書いている。owner 決定 4 が ooxml-rs の挙動を優先してよいとするのは、データを失う場合と参照が古くなる場合だけである。この行は、そのどちらにも当たらない差を「binding rule」として固定し、`Ok` のまま別の式を書く。
- 修正案: note の § 3 で書き込み規則を `Formula(text)`（Journal が `=` を 1 つ外す）に改め、§ 10 の `"==x"` の行を消す。S1 の c02 は pass になるはずである。

### M2（Major）: active sheet の扱いが § 6 に反し、読み取りが別のシートを返す
- 根拠: (1) note は `wb.active = …` を受け付けて保存しないと書く。§ 6 は、実装しないものはアクセスの時点で `UnsupportedFeatureError` にし、「silently never saved」を作らないと定めている。upstream は `activeTab` を保存するので、これは `Ok` のまま黙って結果が違う。(2) note は getter の初期値を書いていない。S1 の試作（`proto/opx_proto.py` L501, L541–544）は `_active = 0` で始め、ファイルの `activeTab` を読まない。`activeTab≠0` で保存されたファイルを `load_workbook` すると、openpyxl で最もよく使う `ws = wb.active` が先頭のシートを返し、スクリプトはそこに黙って書き込む。(3) 「native API が無い」のは Journal と binding の話である。Rust の `Workbook::workbook_views` / `set_workbook_views`（`layout.rs` L281/L291）は `activeTab` を読み書きでき、`sheet_ops/mod.rs` L946– はシートの移動・削除で `activeTab` を付け替えている。§ 7 と同じ形の薄いギャップで足りる。
- 修正案: § 7 に `activeTab` の読み書きのギャップ（例: G-R6 / G-W7、Journal の public メソッド 1 つずつ）を足す。getter はファイルの値から読む。ギャップが入るまでは、setter を `UnsupportedFeatureError` にする。読み取りも `activeTab≠0` を確かめられないうちは拒否する（fail closed）。§ 10 の行はそれに合わせて消すか書き直す。

### m1（Minor）: `freeze_panes` の食い違いの条件が狭すぎる
- 根拠: note は「最初の `sheetView` が view 0 でなく、別に view 0 もあるファイルだけ」で差が出ると書く。`with_view`（`layout.rs` L366–383）は view 0 が無いときに新しい `sheetView workbookViewId="0"` を挿入する。そのため、最初で唯一のビューが `workbookViewId="3"` のファイルでも、書いた freeze は 2 つ目のビューに入る。`pane()` と openpyxl は、元の最初のビューを読む。
- 修正案: 条件を「最初の `sheetView` が view 0 でないファイル（view 0 があってもなくても）」に直す。

### m2（Minor）: § 2 と § 2.1 の本文に note への参照が無い
- 根拠: § 2 は今も per-workbook の value generation を、§ 2.1 は `threading.Lock` を規則として書いている。本文だけを読んで実装すると note と逆になる。
- 修正案: 両節に「S1 の結果で変更: § Post-acceptance notes」の 1 行を足す。

### n1（nit）: 「cell write」にスタイルの書き込みが入るかを明記する
- 根拠: 日付の読み取りは number format に依存する（§ 3）。`cell.number_format = …` や `font` の書き込みも、そのセルの prefetch を無効にする必要がある。「cannot map to a cell set」の対偶としては読めるが、明記したほうが安全である。

## 確認したこと（問題なし）
- S1 の数値（`spikes/0039-openpyxl/README.md`）: RMW は 32.236 / 34.008 / 0.210 s、openpyxl は 0.019 s。書き込みは 0.208 s と 0.014 s で約 15×。どちらも note と一致する。
- § 8 との整合: 「3× を超えたら § 2 が採用する」「10× を超えたらバッチ化。ただし later revision で、M1 の既定ではない」という事前の決定の範囲に収まっている。RLock は § 2.1 の規則（状態の確認から native の戻りまでロックを持つ）を変えていない。
- 「native の書き込みは他のセルのキャッシュ値を再計算しない」という安全性の根拠: 他のセルを変えうる書き込み（テーブルのヘッダーセル `TableHeaderCell`、`SharedFormulaMaster`、`ArrayResultCell`）は拒否される。被覆セルを消す merge は、note が全体の無効化に入れている。
- 日付の範囲: `serial_unchecked`（`registry/dates.rs` L82–102）は、1900 系で 1899-12-31 より前、1904 系で 1904-01-01 より前を `None` にする。行の文言と一致する。マイクロ秒は `bindings/python/src/xlsx_map.rs` L303 でミリ秒に四捨五入される。
- #749 は merged、#750 と #745 は open で、note の書き方と合う。Q3 (A) と § 4 の記述も一致する。
- 同じ ADR に触る open PR は無い。CI（Rust・changes・libreoffice）は緑。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）
