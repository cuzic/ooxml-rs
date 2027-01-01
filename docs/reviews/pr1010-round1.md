# PR #1010 レビュー（Opus, round 1）

対象: fix/openpyxl-1001-border @ 203dd87fdd8abf26407690f1bbae376a1e605e23

## 結論（先に）
converged: yes。Blocker・Major は無い。`Border` への pub フィールド追加は 0.1.0 の crate で、`Format`/`Font` にも同じ形の追加の前例があり（`quote_prefix`、`charset` など）、ADR-0039 の note に記録されている。要素順は XSD と一致し、dxf も同じ順で書く。空の `style` を「色だけの辺」とする規則は、既存ファイルの読みを「表現できない」から値に変えるだけで、書き戻しの意味は変わらない。Minor 3 件は follow-up でよい。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- **公開 API**: リポジトリ内の `Border { … }` リテラル（examples、tests、oracles、spikes、`format.rs` の helper）は、wasm の `decode_border`（この PR で 2 フィールドを足した）以外すべて `..Border::default()` を使う。packages/ と docs に Rust の `Border` リテラルは無い。`Format`/`Font`/`Border`/`Side` はどれも `#[non_exhaustive]` でなく、フィールド追加はこれまでも note だけで行っている（`#[non_exhaustive]` を付けると `..Default::default()` での構築もできなくなるので、代わりにはならない）。Major にしない。
- **要素順**: `reference/ecma-376-transitional-xsd/sml.xsd` の `CT_Border` は `start end left right top bottom diagonal vertical horizontal`。`build_border` と `build_dxf` はどちらも `diagonal` の後に `vertical`、`horizontal` を、設定されたときだけ書く。`start`/`end` の扱い（空なら読み飛ばし、中身があれば拒否）は変わらない。
- **空の `style`**: 書き手は色があれば `<left><color …/></left>`、無ければ `<left/>`。読み手は `style` が無いか `none` で色があるときに `style: ""` を返す（以前は `Err("border colour without a style")` で、セルの書式は not expressible、`border_of_style` は `None`）。`style="none"` + 色の既存 entry は、書き直すと `style` 属性が落ちるが意味は同じ。`Format::validate` は空の `style` だけ enum 検査を飛ばし、色の検査は続ける。`DxfFormat::validate` は `Format::validate` を通るので同じ。
- **wasm/ExcelJS**: JS の `encodeBorder` は style が無い辺に色を送らない（`side?.style ? encodeStyleColor(...) : ''`）ので、`decode_border` の条件変更で JS からの入力は変わらない。`decodeBorder` は style が空の辺を読み飛ばすので、色だけの辺は JS には見えない（以前は border 全体が `undefined`）。
- **codegen**: 差分は `codegen/allowlist/sml.toml` の 2 行、`codegen/report.txt` の 2 行、`generated/sml.rs` の追加 202 行（削除 0）だけ。手での編集は無い。`codegen --check` は CI の Rust ジョブが見る（このレビューの時点で Rust ジョブ、Python windows、libreoffice は実行中。ほかの 14 ジョブは緑）。
- **テスト**: Rust の `border_vertical_horizontal_and_colour_only_side` が順序、`style=""`/`auto` が無いこと、未設定なら要素が無いこと、読み戻しの一致を確かめる。手書きの変異で考えると、読み手の `"vertical" => &mut b.vertical` の削除と、書き手の空 `style` の分岐の削除はこのテストで落ちる。Python 側は compat の書きと読み戻し、`diagonal_direction`、拒否のまま残るもの（`Err ⇒ byte-identical`）を確かめる。

## Findings

### m1（Minor）: `style="none"` + 色の既存 entry は再利用されず、重複する
- 根拠: 読み手は `<left style="none"><color rgb="FFFF0000"/></left>` を `Side { style: "", color }` として返すが、書き手は `<left><color rgb="FFFF0000"/></left>` を書く。borders の重複除去はバイトで比べるので、同じ値を設定すると 2 つ目の entry ができる（#992 m2 と同じ形）。ADR note はこの点に触れていない。
- 修正案: ADR-0039 の #1001 note の Known limitation に 1 行足す（意味での重複除去はしない）。

### m2（Minor）: dxf border の `vertical`/`horizontal` を書く経路にテストが無い
- 根拠: `build_dxf` に足した 2 つの `if b.vertical/horizontal.is_some()` を消しても、PR のテスト（セルの border だけを見る Rust テスト 1 本と Python の compat テスト）は落ちない。
- 修正案: `DxfFormat { border: Some(Border { vertical, horizontal, .. }) }` を条件付き書式で書き、dxf の XML で順序と読み戻し（`condfmt_read`）を確かめるテストを 1 本足す。

### m3（Minor）: 外部で作られたファイルの読みを固定するテストが無い
- 根拠: 読み戻しはすべて自分の書いた出力で確かめている。`<left style="none"><color …/></left>` や Excel が dxf に書く空の `<vertical/><horizontal/>` を含む styles.xml を読むテストが無い。読み手の `None | Some("none")` の腕を `Some(Side { style: style.unwrap_or_default(), .. })` に変える変異（`"none"` が残る）は落ちない。
- 修正案: 手書きの styles.xml で、この 2 つの形が `style: ""` と `None` で読めることを確かめるテストを足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）
