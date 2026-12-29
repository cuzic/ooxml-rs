# PR #776 レビュー（Opus, round 1）

対象: loop-dg2a @ 8f2784390e4f8d1c74c05f19ff4d029da3018066

## 結論（先に）
docs/tasks/dg2a.md のスコープどおりに、`RunFormat` に 8 個、`ParagraphFormat` に 7 個の property が足されている。
新しい property はどれも既存の兄弟要素の間でスキーマ順に入る。`w:tabs` と `w:pBdr` は置き換えとして働き、同じ値の `Set` は
バイト同一、拒否も無変更だった。生成物は allowlist の追加分（report.txt の 21 行）と合う。
Blocker と Major は無い。**converged: yes**。Minor 3 件と nit 1 件は follow-up でよい。

## 前ラウンドの解消状況
round 1 なので無し。

## 確かめたこと（プローブ。コミットしていない）
- **スキーマ順**: 既存の `pPr`（pStyle, keepNext, keepLines, numPr, spacing, ind, jc, rPr）と `rPr`（rStyle, rFonts, b, i, strike,
  color, sz, highlight, u, vertAlign, rtl）に新しい property をすべて `Set` した。結果は
  `…keepLines/pageBreakBefore/widowControl/numPr/pBdr/shd/tabs/bidi/spacing/ind/jc/outlineLvl/rPr` と
  `…i/caps/smallCaps/strike/dstrike/color/spacing/kern/sz/highlight/u/bdr/shd/vertAlign/rtl/lang` で、どちらも `in_slot_order` を満たす。
- **WML を既定名前空間だけで宣言した部品**: 既存の `<tabs>` を別の値で `Set` すると `NamespaceNotInScope` になり、出力はバイト同一。
  `ParagraphBorders::default()` は属性を書かないので `<pBdr/>` を書いて `Ok` になる。これは正しい。
- **`mc:AlternateContent`**: `pPr` に `mc:AlternateContent` があると、既存の `w:tabs` を変える `Set` は `UnresolvedSibling` で拒否され、
  出力はバイト同一（既存の規則）。`w:tabs` の中にある `mc:AlternateContent` は置き換えで消える。これは仕様の「既存の子を消して書き直す」どおり。
- **変更追跡**: `TrackedChanges::set_paragraph_properties` で tabs と pBdr を置き換えると、`w:pPrChange/w:pPr` に元の `w:tabs` が残る。
  `edit` は複製した部品に書くので、途中で失敗しても半端な状態は残らない。
- **深さ**: `write_para_plan` の `+ 4` の検査を外すと `run_format_depth_refusal_leaves_no_new_properties` がバイト同一の assert で落ちる。
  検査が必要なこと、テストが効いていることを確かめた。
- **テーマ属性**: `w:shd` の `w:themeFill` と `w:bdr` の `w:themeColor` は `Set` で消える（テストもある）。

## Findings

### m1（Minor）: 子要素の no-op 判定の「既存が目標の先頭部分」の場合をテストしていない
- 根拠: `replace_children`（format.rs）の `if same && desired.next().is_none()` を `if same` に変えても、`tests/format.rs` は 34 件すべて通る。
  この変異が入ると、既存の `<w:tabs><w:tab w:pos='5'/></w:tabs>` に `tabs: Set([5, 9])` を当てたとき、**`Ok` のまま何も書かない**。
  今の実装は正しい（プローブで `w:pos="9"` が書かれることを確かめた）。
- 修正案: 既存の stop が 1 つで目標が先頭の同じ stop を含む 2 つ、という置き換えのテストを足す（pBdr も top だけ → top と bottom で同じ形）。

### m2（Minor）: `w:bdr` の `Set` が `w:shadow` と `w:frame` も消すが、ADR note にはテーマ属性を消すとしか書いていない
- 根拠: format.rs の `plan_run` は `Border` の `Set` で `themeColor` `themeTint` `themeShade` に加えて `shadow` と `frame` も消す。
  `<w:bdr w:val='single' w:sz='4' w:space='0' w:color='auto' w:shadow='1'/>` に同じ値の `Set` を当てると `w:shadow` が消える
  （バイト同一の no-op にならない）。`Border` に shadow や frame を表すフィールドが無いので、値全体の置き換えとしては筋が通る。
  `pBdr` の置き換えでも同じ属性は落ちる。ただ ADR-0007 の note には「overriding theme attributes」としか書いていない。
- 修正案: note に「`Border` で表せない `w:shadow` `w:frame` も消える（値全体の置き換え）」と 1 文足す。

### m3（Minor）: 数値の同値判定に `str::trim` を使っていて、XML の空白以外も無視する（codex の P2）
- 根拠: `matches_attr` は `actual.trim().parse::<i64>()` で比べる。`trim` は Unicode の空白（U+3000 など）も取るので、
  `w:val="\u{3000}13"`（スキーマでは不正）に `char_spacing: Set(13)` を当てると no-op になり、不正な値が残る。
  色の比較は `trim_xml_ws` を使っていて、ここだけ揃っていない。壊れた入力にしか起きず、出力を新しく壊すことは無い。
- 修正案: `ooxml_core::value::trim_xml_ws` に揃える。

### n1（nit）: `lang: Set(Lang::default())` は、`w:lang` が無い run に空の `<w:lang/>` を書く
- 根拠: `push` の `!(kind == Kind::Languages && existing.is_none())`。スキーマ上は正しい（属性はすべて省略可）が、意味が無い要素になる。
- 修正案: 3 つとも `None` のときは書かない（または `Clear` と同じに扱う）。どちらにするかを doc コメントに書く。

## 他の open PR との干渉
- **#775（loop-dg3a、表の作成）**: `git merge-tree` で `codegen/report.txt` と `crates/ooxml-schema/src/generated/wml.rs` が衝突する
  （どちらも allowlist の `[write]` に足して再生成しているため）。`codegen/allowlist/wml.toml` と `crates/ooxml-docx/src/lib.rs` は
  自動で解ける（lib.rs は別の行）。後からマージする方は、main を取り込んだあと手で解かずに `cargo xtask codegen` で生成物を作り直す必要がある。
  `CT_TblPr` の slot（`w:shd`、`w:tblBorders` など）が持つ `ChildOf` は、両方の allowlist が揃うと変わる可能性がある。
- **公開名**: `ooxml_docx` に足す名前（`Border` `BorderStyle` `Shading` `ShadingPattern` `TabStop` `TabKind` `TabLeader` `Lang`
  `ParagraphBorders`）と、#775 の名前（`TableWidth` `TableLayout` `TableAlignment` `CellSpec` `RowSpec` など）は重ならない。
  生成型の `wml::Spacing`（rPr）と `wml::SpacingBetweenLines`（pPr）、#775 の `wml::Table*` も重ならない。
  dg3b はこの PR の `Border` / `Shading` と、生成型の `TopBorder` などを使い回せる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）
