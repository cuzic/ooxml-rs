# PR #786 レビュー（Opus, round 1）

対象: loop-dg3b @ 91e9c8dd244706817c250df6efb0b91052f510d8

## 結論（先に）
tblPr（tblBorders → shd → tblLayout → tblCellMar）と tcPr（tcBorders → shd → tcMar → vAlign）の子の順序は
transitional wml.xsd の CT_TblPrBase / CT_TcPrInner どおりで、tblBorders / tcBorders / tblCellMar / tcMar の
override も XSD の sequence（top, start, left, bottom, end, right, insideH, insideV[, tl2br, tr2bl]）と一致する。
生成型は追加のみで既存の公開名の変更は無い。新しい拒否は深さ（TooDeep）だけで、書き込み前に検査され byte-identical のテストがある。
Blocker / Major は無い。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- スキーマ順: `reference/ecma-376-transitional-xsd/wml.xsd` の CT_TblPrBase（tblW, jc, tblCellSpacing, tblInd, tblBorders, shd, tblLayout, tblCellMar, tblLook）、
  CT_TcPrInner（tcW, gridSpan, hMerge, vMerge, tcBorders, shd, noWrap, tcMar, textDirection, tcFitText, vAlign）と、
  `decorated_table_round_trip_and_locality` の期待文字列を照合。挿入は型付き slot なので既存の tblW/jc/tblInd/tblLayout、tcW/gridSpan/vMerge/vAlign との並びも slot 順になる。
- 値域: `Border { size: u8, space: u32 }`、`Color::{Auto, Rgb(u8,u8,u8)}`、`ShadingPattern` は型で閉じており、dg2a の `border_attrs` / `shading_attrs` を共有。themeColor 系は書かない。拒否すべき値は型上存在しない。
- 空グループ: 全 `None` の `TableBorders` / `CellBorders` / `CellMargins` は要素を書かず、`has_sides` も非既定値でしか真にならないので空の tcPr を作らない（dg3a の「tcPr を書かない条件」を維持）。
- 深さ: `path.len() + 5 + has_properties + has_sides`。tc/tcPr/tcBorders/<side> は tc/tcPr/<prop> より 1 段深いので正しい。表レベル（tbl/tblPr/tblBorders/<side>）は tbl/tr/tc/p を超えない。
  `decorated_table_atomic_refusals` が境界の両側（borders あり・margins ありで拒否、両方無しで成功）を押さえている。
- dg3a の挙動（容器の最後に表が来たときの空 w:p、グリッド検査）はコード上触られていない。グリッド不一致の拒否は装飾付き spec でも byte-identical（テストあり）。
- 生成物: `wml.rs` の大きな差分は並び替えで、公開名の集合差分は追加 13 型（+ View/ViewMut）のみ。report.txt の EcmaOrder 診断 4 件が override で解消。
- 手書き変異（コミットしない）:
  1. `has_sides` を深さ計算から外す → `decorated_table_atomic_refusals` が落ちる。
  2. `self.borders.filter(...)` を外す（空の tblBorders を書く）→ `decorated_table_empty_groups_are_omitted` が落ちる。
  3. `has_properties` から `self.shading.is_some()` を外す → **全 35 テスト通過**（m1）。
- manual_check のファイルは追加されていない（仕様も求めていない）ので `tools/lo-check/expected.json` と番号の衝突は無い。
- main とは衝突なし（`git merge-tree` クリーン、GitHub も MERGEABLE）。CI はレビュー時点で Rust 本体ジョブが pending。

## Findings

### m1（Minor）: 網掛けだけのセルの tcPr を押さえるテストが無い
- 根拠: 変異 3（`CellSpec::has_properties` から `self.shading.is_some()` を削る）で `cargo test -p ooxml-docx --test tables` が全通過。
  `decorated_table()` のセルは vAlign などを併せ持つため、shading 単独のセルで tcPr が丸ごと落ちる退行（Ok での黙った欠落）を検出できない。挙動自体は正しい。
- 修正案: `CellSpec { shading: Some(..), ..Default::default() }` だけのセルを挿入し、`<w:tcPr><w:shd .../></w:tcPr>` を確認するテストを足す。

### m2（Minor）: PR #785 と ADR-0011 の末尾追記が衝突する
- 根拠: `git merge-tree origin/loop-dg2b HEAD` で `docs/adr/0011-docx-phase2-structure.md` が CONFLICT（両 PR とも G3a note の直後に節を追記）。
  format.rs と lib.rs は自動マージできる。
- 修正案: 後からマージする側で main を取り込み、両方の節を残す（G2b → G3b の順など）。

### n1（nit）: tblCellMar の left/right に pct や 32767 超を書ける
- 根拠: ECMA XSD は CT_TblWidth（ST_MeasurementOrPercent）なので仕様の「スキーマが許す範囲」には合う。
  ただし Open XML SDK は CT_TblWidthDxaNil（w:w は Int16、type は dxa/nil）として扱っており、Word がこれを読み飛ばすか拒むかは未確認。
- 修正案: 対応不要。LibreOffice / Word で確かめる機会があれば ADR-0011 の note に結果を残す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）
