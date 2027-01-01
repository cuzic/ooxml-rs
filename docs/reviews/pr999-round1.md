# PR #999 レビュー（Opus, round 1）

対象: fix/openpyxl-992-patternfill @ 3fa788d7c7b5d4e455e638da9c93059b9006ba2f

## 結論（先に）
Blocker・Major は無い。`Fill::Pattern{"none", 色あり}` の書き方が変わるが、セルの fill では `patternType` の省略は none と同じ意味で
（Excel の既定、LibreOffice の `getToken(XML_patternType, XML_none)`）、reader も省略を `"none"` に読むので意味は変わらない。
dxf は別の builder（`build_dxf` 内）と compat 側 `_fill_native` を通るので影響しない。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 上流の主張: openpyxl 3.1.5 をスクラッチの venv で実行して確認した。`PatternFill(fgColor, bgColor)`、`fill_type="none"`+`fgColor`、
  `patternType="none"`+両色のどれも `<patternFill><fgColor/>[<bgColor/>]</patternFill>`（属性なし、既定 bgColor なし）を書き、
  `patternType None` と与えた色で読み戻る。上流は `"none"` を `None` に正規化するので、明示の `"none"`+色も同じ形になる（compat の `choice` と一致）。
- `build_fill` の呼び出し元は registry/styles.rs の中だけ（reserved の NoFill/gray125、cell/range/named style、export）。
  reserved の fill 0 は `Fill::NoFill` なので、正準の `none` キーは変わらない。
- dxf: `build_dxf` は自前の patternFill 書き出しで、`solid` だけ属性を省く。今回の変更は届かない。compat の `DifferentialStyle` は
  `patternType None`+色を `_fill_native` で solid にしてから渡すので、`_native_fields` の変更の影響を受けない。
- 他の経路: wasm の `decode_fill`（`crates/ooxml-xlsx-wasm/src/lib.rs`）と Python native の `fill_arg` は `"none"`+色を
  `Fill::Pattern` のまま渡すので、どちらも新しい形になる（m1）。journal の oracle には `"none"`+色の fill は無い。
- テスト: Rust の `colour_only_fill_has_no_pattern_type` は属性の有無、既定 bgColor の有無、色なし `none` の不変を押さえる。
  `colour_only = false`、bg 側の `!colour_only &&` の削除、`set_attr` の条件の削除はどれもこのテストで落ちる（読んで確認）。
  pytest は 4 形のバイトと読み戻し、色なし・明示 `none` が fill を増やさないことを見る。削除した c2 の拒否ケースは
  pf テストの `dict(fgColor="FF0000")` が正の形で置き換えている。

## Findings
### m1（Minor）: 挙動変更の記録が Rust だけ
- 根拠: `fill_arg`（bindings/python/src/workbook.rs）は以前 `"none"`+色を `Fill::NoFill`（色を捨てて fill 0 を再利用）にしていたが、
  今は色付きの新しい fill を足す。wasm の `decode_fill` 経由の ExcelJS `{type:'pattern', pattern:'none', fgColor}` も属性なしの形になる
  （ExcelJS 自身は `patternType="none"` を書く。以前の形も既定 bgColor 付きで一致していなかったので退行ではない）。
  ADR-0039 の note は native Rust の変化だけを書いている。
- 修正案: note に Python native API（`fill_arg`）と xlsx パッケージ（wasm）でも同じ形になることを 1 行足す。

### m2（Minor）: 旧形式の fill と同じ値を設定すると新しい entry が増える
- 根拠: fill の再利用は描画したバイト列がキー（`entry` の `reuse`）。以前の版が書いた、または Excel などが書いた
  `<patternFill patternType="none"><fgColor/>…</patternFill>` は、読むと `Fill::Pattern{"none", …}` になるが、同じ値を設定し直すと
  属性なしで描画されて一致せず、意味が同じ fill がもう 1 つ増える。見た目は変わらない。
- 修正案: 対応不要でもよい。直すなら follow-up で、既存 entry の再利用キーを `fill_from_node` の値で作る。

### n1（nit）: `Fill::Pattern::pattern` の rustdoc が「`patternType`」のまま
- 根拠: crates/ooxml-xlsx/src/registry/format.rs の `pattern` のドキュメント。`"none"`+色では属性を書かない。
- 修正案: 「`"none"` に色があるときは属性を書かない（#992）」と 1 文足す。

## CI
レビュー時点で Python binding（ubuntu/windows）、XLSX package tests・browser、libreoffice、openpyxl read-back、chunked readers は緑。
`test, clippy, codegen --check (Rust 1.99)` はまだ走っている（マージ前に緑を確認すること）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
