# PR #691 レビュー（Opus, round 1）

対象: impl/pptx-add-shape @ af2f29e8193a04dd665aa4318d1bd6ecb4e94b08

## 結論（先に）
Blocker・Major は見つからなかった。共有化後の `add_text_box` の出力は main とバイト単位で同一（既存デッキ・`Presentation::new()` の両方。差は `docProps/core.xml` の時刻だけ）。
`set_shadow` の拒否（effectDag、影以外の効果、2 つの effectLst、spPr 内の AC、group、graphic frame）は `Some`/`None` とも byte-identical で、
effectLst は spPr の正しい位置（ln の後、scene3d/sp3d/extLst の前）に入る。生成物の変更は追加だけで、公開名の変更はない。converged: yes。

## 前ラウンドの解消状況
round 1 のため該当なし。

## 検証
- 手元（heavy.sh、自分用 target）: `cargo test -p ooxml-pptx --all-features` 全緑（`add_shape` 6 件）、`cargo clippy -p ooxml-pptx --all-targets --all-features -- -D warnings` 緑、`cargo xtask codegen --check` 緑。
- プローブ（コミットしない）:
  - `add_text_box`（`&`・`<`・改行・`"` を含む本文と空本文の 2 個）を PR と origin/main で実行し、出力を比較 → 同一。
  - spPr が `xfrm, prstGeom, solidFill, ln` + `scene3d, sp3d, extLst` / 既存 `effectLst(innerShdw, outerShdw)` + `scene3d` / `extLst` のみ / 空の `effectLst` → いずれも effectLst は ln の直後・scene3d/extLst の前に 1 つ。既存 list はその場で置き換え、`None` で消える。
  - 拒否（Some/None とも出力不変）: `p:grpSp`、`p:graphicFrame`、spPr 内の `mc:AlternateContent`、`effectLst(outerShdw, glow)`、effectLst 2 つ、`effectDag` のみで `None`。
  - `set_name("a&b<c\"d'e>\t\n]]>")` → `&amp;` `&lt;` `&quot;` `&#9;` `&#10;` でエスケープされ、再読込で元の文字列に戻る。対象は `p:nvSpPr/p:cNvPr` だけ。
  - `p:cxnSp` と空の `p:spPr` にも影が付く（許容でよい）。AC 内の図形は `shape_mut_by_id` で `InsideAlternateContent`（既存の挙動）。
- 生成物: `dml.rs`/`pml.rs`/`wml.rs` とも追加のみ（削除 0 行）。`wml.rs` の差は WordprocessingML 側の `ShapeProperties`（`CT_ShapeProperties` を共有）に `effect_list` 系のアクセサと `ChildOf` が増えたもので、allowlist 追加の副作用として妥当。ADR-0002 の note は不要。

## Findings
### m1（Minor）: `alpha: Some(..)` と `color.transforms` の `Alpha` を併用すると `a:alpha` が 2 つ書かれる
- 根拠: `ColorSpec` に `ColorTransform::Alpha(10)` を入れ、`alpha: Some(5)` で `set_shadow` → `<a:srgbClr val="010203"><a:alpha val="10"/><a:alpha val="5"/></a:srgbClr>`（shape_properties.rs `effective_color`）。スキーマ上は有効だが、どちらが効くかは読み手次第で、API の意図（alpha は影の透明度）とずれる。
- 修正案: 両方あるときは `ValueOutOfRange`/`InvalidArgument` で拒否するか、doc に「`alpha` は色の変換列の末尾に追加される」と明記する。

### m2（Minor）: group と graphic frame での `set_shadow` の拒否、および `p:sp` 以外での `set_name` にテストが無い
- 根拠: tests/add_shape.rs は `effectDag` と `glow` だけ。プローブでは group/graphic frame とも `UnsupportedContent` で byte-identical だった（挙動は正しい）。
- 修正案: `shadow_refuses_effect_trees_and_foreign_effects` に `p:grpSp`・`p:graphicFrame` の 2 ケースを足す。`set_name` は `p:pic` か graphic frame で 1 ケース。

### n1（nit）: ADR-0016 の note が `wml.rs`・`pml.rs` への追加に触れていない
- 根拠: note は「No generated public names were changed」のみ。正しいが、WordprocessingML の `ShapePropertiesView(Mut)` にもアクセサが増えたことを書くと後で追いやすい。
- 修正案: 「`CT_ShapeProperties` を共有する pml/wml の `ShapeProperties`・`GroupShapeProperties` に `effect_list` 系アクセサが追加された（追加のみ）」と 1 文足す。

### n2（nit）: #687 と allowlist（dml.toml）・生成物（dml.rs/pml.rs）が重なる
- 根拠: #687 は `a:CT_ShapeLocking/a:spLocks` を追加。後からマージする側は main を取り込んで `cargo xtask codegen` で再生成する必要がある（手で解かない）。
- 修正案: 対応不要。マージ順の注意として記録。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）
