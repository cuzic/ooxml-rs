# PR #751 レビュー（Opus, round 1）

対象: impl/opx-gr1 @ 316cb180ad208dabfe8fa8f147ab778f183d4abb

## 結論（先に）
F12（xf index を出さない）、拒否の無変更、xfId≠0 の扱い（cellXfs の自分のグループだけを読み、名前付きスタイルを混ぜない）は ADR-0039 § 4 / G-R1 に合っている。
ただし openpyxl 3.1.5 と同じセルを読み比べると、`Ok` のまま黙って違う値を返す経路が 2 つある。
1 つは val="0" の outline/shadow/condense/extend を True と返すこと。もう 1 つは定義のない組み込み numFmtId 5–8・41–44 を "General" と返すことで、41–44 は Excel の桁区切り・通貨スタイルが使う。
converged: no（Major 2）。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: `<outline val="0"/>` などが True として返る（Ok での黙った誤り）
- 根拠: `bindings/python/src/cell_styles.rs` の `font()` は `outline/shadow/condense/extend` を
  `has(DECLARED_FONT_*)`（要素があるかどうかのビット）で返す。`registry/read.rs` `read_font_with` は outline/shadow の `val` を捨てて
  ビットだけを立て、`declared_font_fields` は condense/extend にも val に関係なくビットを立てる。
  condense/extend は `x.condense`/`x.extend` に val が入っているのに、バインディングはその値を使っていない。
  プローブ（`rev751/mk.py` の D1、`<font><outline val="0"/><shadow val="0"/><condense val="0"/><extend val="0"/>…`）を
  openpyxl で読むと `outline False shadow False condense False extend False` になる（要素が無いときは 4 つとも None）。
  ooxml-rs は 4 つとも `True` を返す。openpyxl の `Font(outline=False)` は `<outline val="0"/>` を書くので、openpyxl が保存したファイルにはこの形が実際に現れる。
- 修正案: Rust 側で 4 つとも値を持つ（または val が真でない outline/shadow は G-R1 で NotExpressible にする）。
  バインディングは要素の有無でなく値を返す。`val="0"` のテストを付ける。

### M2（Major）: 定義の無い組み込み numFmtId 5–8・41–44 が "General" になる
- 根拠: `num_fmt` は `number_format_for_style` → `number_format_code` を使う。`registry/format.rs` の `BUILTIN` には
  5–8・41–44 が無く、numFmts にも定義が無いと `unwrap_or_else(|| "General")` に落ちる。openpyxl は
  `BUILTIN_FORMATS`（0–22, 37–49）から返す。プローブ H1（numFmtId=5）は openpyxl では `'"$"#,##0_);("$"#,##0)'`、ooxml-rs では "General" になる。
  41–44 は Excel の「桁区切りスタイル」「通貨スタイル」が使う ID で、cellXfs によく出る。ADR § 6（黙って既定値にしない）に反し、
  ADR の「number format code always」も満たさない。定義の無い ID ≥164（openpyxl は IndexError）も同じく黙って "General" になる。
- 修正案: コードの分からない ID は "General" にしない。ID を結果に残すか（例: 組み込み ID を持つ値）、そのグループを NotExpressible にする。
  5–8・41–44 の文字列を openpyxl と同じにするかどうかは、互換層で決めるか Open question に上げる。5・43・200 のテストを付ける。

### m1（Minor）: strike / wrapText / shrinkToFit の `val="0"` と「属性・要素が無い」を区別できない（PR の Open question への回答）
- 根拠: プローブでは、openpyxl は `b`/`i` について、要素が無いときも `val="0"` のときも **どちらも False** を返す（A1/B1）。
  したがって `<b val="0"/>` の問題は M1 の互換層に影響しない。一方 `strike` は要素が無いと None、`val="0"` だと False になり（F1）、
  `wrap_text` も属性が無いと None、`wrapText="0"` だと False になる（J1/K1）。ooxml-rs はどちらも `False` を返すので、互換層は None と False のどちらかに決め打ちするしかない。
  値は falsy で見た目は変わらないが、ハーネスの比較では差として出る。
- 修正案: 区別できる型にする（`Option<bool>` か declared ビット）。それまでは § 10 の known difference に載せる。

### m2（Minor）: cellXfs の範囲外の `s` が既定のグループとして読まれる
- 根拠: `cell_style_read.rs` で `xf` が None になると、`id()` が `Some(0)` を返して fonts[0]/fills[0]/borders[0]/既定の alignment になる。
  openpyxl はこのファイルの読み込みで IndexError になる（プローブ p2.xlsx、s="99"）。
- 修正案: `xf` が無いときは全グループを NotExpressible にする（または Err）。

### m3（Minor）: styles part の無いブックで font の name/size が無いものとして返る
- 根拠: openpyxl は既定のスタイルシートを使い、`Calibri 11.0` を返す（プローブ）。ooxml-rs は空の DeclaredFont（fields=0）を返す。
- 修正案: § 10 に known difference として載せるか、互換層で既定値を入れると決めて ADR の note に書く。

### m4（Minor）: ADR § 7 の「`View::resolved_style` を拡張する」と違い、別の読み取り経路を新設している
- 根拠: `resolved_style` は従来どおり `cell_font`（`font_from_node`。name/sz が無いと None）と `cell_fill`（fillId=0 は None）を使う。
  そのため同じセルを 2 つの公開経路で読むと、font と fill の結果が食い違う。alignment も `registry/read.rs` の緩い
  `alignment_from_node` と、今回の厳格な版の 2 つになった。
- 修正案: `resolved_style` を `cell_style_read` の上に作り直すか、2 つの経路がある理由を ADR-0039 の post-acceptance note に書く。

### n1（nit）
- Python の session style テストは `write_cells` だけで、セッション中の xf を作っていない（PR 本文にも明記あり。Rust 側のテストが覆っている）。
- 1 セルごとに styles part を引き、`nth()` で表を線形に走査する。最大 100 万セルなので、範囲が広いと遅くなりうる。S1 の計測対象として扱う。
- #746 と `journal/public.rs`、`workbook.rs`、`_native.pyi` が重なる。マージの順番に注意する。
- CI はこの head ではまだ報告が無い。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 1）
