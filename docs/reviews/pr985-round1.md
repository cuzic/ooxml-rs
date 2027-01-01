# PR #985 レビュー（Opus, round 1）

対象: fix/openpyxl-873-native-gaps @ de858e8a819d9b0ab5717d9621759acd71cf737d

## 結論（先に）
Blocker/Major なし。upstream 3.1.5 の出力と一致し（`Font(bold=False, italic=False, strike=False, condense=False, extend=False)` → `<font><strike val="0"/>…<condense val="0"/><extend val="0"/></font>`、`b`/`i` は出ない）、Journal 経路と逐次経路は同じ `build_font_with` を通る。
残りは native API の端（rich text と dxf で `off` が黙って捨てられる）と文書の Minor だけ。converged: yes。

## 前ラウンドの解消状況
初回。

## 確認したこと
- upstream: openpyxl 3.1.5 の `styles/fonts.py` は `b`/`i` が `NestedBool(to_tree=_no_value)`（真のときだけ書く）、`strike`/`outline`/`shadow`/`condense`/`extend` は `NestedBool(allow_none=True)`（`None` 以外は `val=safe_string(v)`）。実行して `<font><strike val="0"/><outline val="0"/><shadow val="0"/><condense val="0"/><extend val="0"/></font>` を確認。dxf でも `b=False` は何も書かないので、`DxfFont.bold=false` で何も出ないのと一致する。
- 既存の呼び出し元のバイト（観点 1）: Python binding は PR 前、condense/extend のビットを値が真のときしか立てなかったので、binding 経由で出力が変わる呼び出しはない。変わるのは Rust で「ビットあり・値 false」の `DeclaredFont` を渡す呼び出し（たとえば読んだ `<condense val="0"/>` をそのまま書き戻す場合）で、元の XML に近づく方向。ADR-0039 の note に「before, … wrote nothing」と書かれている。wasm（`crates/ooxml-xlsx-wasm`）は `DeclaredFont` を書かず、`fields` を JS に渡すだけ。`packages/xlsx/src/exceljs-rich-text.js` はビットをマスクで読むので、bit 64 が増えても影響しない。
- `Part::Session` の読み直し（styles.rs 2442 付近）: セッション内で書いたフォントは読み直すと STRIKE ビットが立つが、`build_font_with(.., false)` で同じバイトに戻る（`<strike/>` は真の枝、`val="0"` は declared の枝）。
- Err ⇒ byte-identical: `off` の検証（`declared_font_arg`）、dxf の拒否（Python 側）、outline/shadow の拒否は、どれも `on_sheet` より前で起きる。`test_remaining_font_refusals_leave_the_workbook_byte_identical` は `outline=False` で拒否してもバイトが同じままであることを確かめている。
- `declared_font_arg` への統合（観点 5）: 3 か所の旧コードと同じ手順（font_parts → condense/extend のビット → name/size）に `off` の処理を足しただけ。`add_named_style` と `line_style_arg` も同じ関数を通るようになったが、`off` がなければ旧コードと同じ値になる。
- 手書き変異: `declared` の `!plain &&` を消す（素の `Font` も `val="0"` を書く）と、`tests/phase2.rs` の `inherit_and_default_font` と `from_scratch_matches_rust_xlsxwriter` が落ちる（killed）。oracle の `cell_styles` 9 件は、この変異では落ちない。strike の枝を殺す変異については、PR 本文で killed と報告されている。
- CI: Python binding（ubuntu/windows）、xlsx 系、libreoffice は緑。Rust ジョブ（test, clippy, codegen）はレビュー時点で pending。
- 同じファイルに触る open PR はない。

## Findings
### m1（Minor）: rich text では STRIKE/`off` のビットが効かず、黙って捨てられる
- 根拠: `registry/strings.rs` の `build_rpr` は STRIKE ビットを見ず、condense/extend も値が真のときしか書かない。一方、native の `set_rich_text`（workbook.rs 942）は `declared_font_arg` を通るので `off=("strike",)` を受け付け、`Ok` を返したまま何も書かない。同じ `DeclaredFont` でも、`set_declared_font` と `set_rich_string_declared` で意味が違うことになった。compat 層では `InlineFont._native_fields` が今も False を拒否するので、公開の経路からは届かない。
- 修正案: `build_rpr` でも同じ規則で `val="0"` を書くか、`set_rich_text` で `off` を拒否し、`DECLARED_FONT_STRIKE` の doc に rich text では効かないと書く。

### m2（Minor）: dxf の native 引数が `off` を黙って受け付ける
- 根拠: `font_parts` の declared 用 allowlist に `"off"` が入ったため、`cf.rs::dxf_arg`（`font_parts(.., true)`）は PR 前なら unknown key で拒否していた `off` を受け付けて捨てる。Python の `DifferentialStyle` は先に拒否するので、compat 層からは届かない。
- 修正案: `off` を `declared_font_arg` だけで読み、`dxf_arg` で `off` が来たら拒否する。

### m3（Minor）: 「additive」という書き方と、読み側の変化の記録
- 根拠: PR 本文は Rust の変更を additive と書いているが、実際には公開の挙動変更が 2 つある。1 つは、読んだ `fields`（`CellStyleRead.font`、`declared_rich_text`、`read_shared_text_with_font_fields` → wasm）に、`strike` を含むフォントで bit 64 が立つこと。もう 1 つは、condense/extend の「ビットあり・値 false」の書き込み。ADR note には両方の事実が書かれているが、「public behaviour change」とは明記していない。`streaming_manifest.rs` 113 行の doc コメントも、ビットの一覧に strike が無く古い。
- 修正案: ADR note に「Public behaviour change:」の行を 1 つ足し、streaming_manifest の doc コメントに strike（bit 6）を加える。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）。マージは Rust ジョブの緑が条件。
