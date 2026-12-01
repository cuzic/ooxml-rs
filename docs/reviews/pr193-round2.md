# PR #193 レビュー（Opus, round 2）

対象: impl/xlsx-phase5e1-charts @ 3f4bd2999a8f753ee15470204f0f18385e576c3d

## 結論（先に）
round 1 の M1・M2・m2 はプローブで解消を確認した。`c:v`（strCache の点とリテラルの系列名）は
ST_Xstring で符号化され、出力は厳密な XML パーサーで読めて、復号すると元の文字列に戻る。
bar/column/pie/area の非 `Automatic` marker は `InvalidChart` で拒否され、出力は byte-identical。
列全体・行全体は使用範囲だけを読み、未保存の編集も反映する。修正による退行は見つからなかった。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- M1: 解消。`template.rs` の `str_value`（`encode` → `partial_escape`）を strCache と `tx/v` の両方で使う。
- M2: 解消。`prepare` の先頭（参照解決の前）で 4 種類の非 `Automatic` を拒否。line/scatter は従来どおり。
- m1: 未対応（意図どおり。RX と同じ順。owner の Excel チェック待ちのまま）。
- m2: 解消。`used_range`（index の最後の行・列、dimension は見ない）で読む。ADR の note も更新済み。

## プローブ（コミットしていない）
- M1: `a\u{1}b`、`_x0042_`、`z\u{FFFE}`、`_x005F_x0041_` をカテゴリ（範囲と `$A:$A`）に、
  `nm\u{1F}_x0043_` を系列名の参照セルに、`lit_x0044_\t` をリテラル系列名に使った line chart を
  保存後に再読込して `insert_chart` → `Ok(2)`。chart part は Python の `xml.etree`（厳密な XML 1.0）で
  parse でき、各 `c:v` は `a_x0001_b` / `_x005F_x0042_` / `z_xFFFE_` / `_x005F_x005F_x005F_x0041_` /
  `nm_x001F__x005F_x0043_` / `lit_x005F_x0044_<TAB>` で、`_xHHHH_` を復号すると入力と一致する。
  数値キャッシュは `format_f64` の出力だけなので影響なし。
- リテラル系列名の `\u{1}`、`title` の `\u{1}`、`x_axis_title` の `\u{FFFF}`、`y_axis_title` の `\u{0}` は
  すべて `InvalidChart` で、`to_bytes` は入力とバイト単位で同一（`a:t` は xsd:string なので拒否で正しい）。
- M2: 6 種類 × {Automatic, None, Circle, Triangle}、marker は 2 番目の系列に指定。
  bar/column/pie/area は Automatic だけ `Ok`（`<c:marker` 0 個）、ほか 3 つは `InvalidChart` で byte-identical。
  line/scatter は全部 `Ok`。`ChartMarker::None`（`symbol val="none"`）も 4 種類では拒否されるが、
  doc（"only Automatic is accepted"）と一致し、スキーマ上も書けないので妥当。
- m2（`$A:$A` / `$2:$2` / `$A:$C` × カテゴリ `$A$1:$A$3` / `$1:$1` / `$B:$B`）:
  - 空シート、`<row>` だけでセルが無いシート: 範囲は `None`、`<c:ptCount val="0"/>` だけのキャッシュ。
    XSD 上は有効（`CT_NumData` は `formatCode` 必須・`pt` 0 個可、`CT_StrData` も `pt` 0 個可）。
  - C 列にだけセル（C1, C5）: `$A:$A` は ptCount 5（空の点）、`$2:$2` は ptCount 3、`$A:$C` は 15。
  - A2 と空の `<row r="9"/>`: 空行は使用範囲に入らない（ptCount 2）。
  - `<c r="Z1000" s="0"/>`（値の無いスタイル付きセル）は使用範囲に入る（`$A:$A` が 1000 点）。Excel の used range と同じで妥当。
  - 同じセッションで未保存の `write_number`（A1, A10, F5）→ `$A:$A` は 10 点、`$5:$5` は 6 点。
    再読込後に index を作ってから A20・J5 を書いても 20 点・10 点で、新しいセルを見ている。
    `clear_value` 後もセル要素が残るので 10 点のまま（スタイル付きセルと同じ扱い）。
  - 値とカテゴリの長さが違う（`$A:$C` を row-major で 6 点、`$B:$B` が 2 点）のは、2-D 範囲の既存仕様どおり。
  - 出力した chart part はすべて厳密な XML として parse できた。
- 拒否の順序: whole column/row の `used_range` は `parse_ref` 内で `ensure_index` を呼ぶだけで、
  plan より前・変更なしなので、壊れた行（順序違反など）の拒否も byte-identical のまま。
- 他の open PR: #187 が ADR-0017 を触るだけ（追記の衝突のみの見込み）。`lib.rs` / `escape.rs` / `charts/` を触る PR は無い。

## Findings

### m3（Minor）: 空の使用範囲で `ptCount 0` のキャッシュを書く（RX はキャッシュ自体を省く）
- 根拠: 空シートの `$A:$A` → `<c:numRef><c:f>Sheet1!$A:$A</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="0"/></c:numCache></c:numRef>`。
  XSD 上は有効で、Python の XML パーサーも読める。rust_xlsxwriter 0.102 の `write_num_ref` / `write_str_ref` は
  `cache.has_data()` が偽ならキャッシュ要素を書かない。Excel が `ptCount val="0"` を修復なしで開くかは未確認。
- 修正案: XL チェック（Test oracles 7）に空シートの列全体参照を 1 件足して確かめる。問題があれば RX と同じくキャッシュを省く。

### n1（nit）: `#[doc(hidden)] pub mod escape` が `__` 接頭辞の慣例から外れている
- 根拠: `lib.rs:68-70`。ほかのテスト用フックは `__surface_kinds` / `__formula_parses` / `ApplyStep` のように
  `__` か用途の明らかな名前で、`ooxml_xlsx::escape::{encode, decode}` は普通の公開 API に見える。
  API スナップショット（public-api / semver-checks）や `__surface_kinds` の網羅テストは無いので、CI や binding への影響は無い。
- 修正案: 必要なら `pub use escape::decode as __xstring_decode` のような hidden 再公開にして、モジュールは private に戻す。follow-up でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2（m1 継続、m3）/ nit 1）
