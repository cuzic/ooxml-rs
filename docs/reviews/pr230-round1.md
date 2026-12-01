# PR #230 レビュー（Opus, round 1）

対象: impl/0023-u2-workbook-writes @ fe4a95ead12932e431786deaf9e1861b57b2809a

## 結論（先に）
converged: yes。Blocker / Major は見つからなかった。新しい拒否はどれも、バッチの先頭で新しい xf を要する書き込みが
通ったあとに出ても入力とバイト単位で同一で、後続の書き込みにも状態が漏れない。`DateKind` と `is_date_format` の関係は
ランダムな 40 万件の形式コードで食い違いが 0 件だった。Journal の新しい呼び出しは逐次の結果と一致し、replay でも同じバイト列になる。
残るのは Minor 2 件で、組み込み形式が再定義された workbook での過剰拒否（記録もテストも無い）と、Journal の field 割り当てを固定するテストの穴。
レビュー時点で CI の `test, clippy, codegen --check` は pending で、ほかのジョブ（Python binding ubuntu/windows を含む）は緑だった。

## 前ラウンドの解消状況
（round 1 のため無し）

## プローブで確かめたこと（いずれも問題なし）
- **Err ⇒ byte-identical と原子性**: `[DateTime(t, Time)（新しい xf が要る）, …, 不正な書き込み]` の形のバッチで、
  MergedCell、DuplicateCellWrite、負・-inf の `Duration`、`DateTime(_, Elapsed)`、DateOutOfRange（1904 年系の 1903-12-31）、
  NaN の `Number`、ArrayResultCell、RichValueCell、SharedFormulaMaster を試した。`write_cells` と `write_cells_with_styles` の
  どちらでも `to_bytes` は入力と同一だった。拒否のあとに無関係な `Number` を書いた結果は、新しく開いた workbook に同じ書き込みをした結果と
  バイト単位で同一で、cellXfs の増加は無かった。
- **`worksheet_ref`**: dialogsheet と xlMacrosheet は、Index で指定しても名前の大小文字を変えて指定しても `NotAWorksheet` を返した。
  Index はシートの種類を問わず数える（Index(2) が "C"）。完全一致を優先する点と、同じに畳まれる名前が `NoSuchSheet` になる点は既存のテストにある。
  private な `sheet_position` は使っていない（`sheet_index` と `worksheet_at` を通る）。
- **形式の規則と dedupe**: 太字、塗り、罫線、中央揃え、unlocked の付いた 14 のセルに `DateTime(_, Time)` を書くと 21、`Duration` を書くと 46 になり、
  ほかの部分はすべて保たれた。同じ Time の書き込みを 2 セルに 2 回行っても xf は 1 つしか増えない。同じ値をもう一度書いた結果はバイト単位で同一。
- **1904 年系と time-only**: time-only の値は両方の年系で serial が [0,1) に入り、形式は 21 になる。DateTime は 22、Date は 14。
  `23:59:59.999` を読み戻すと 59.99899… 秒になるが、これは既存の読み取り側の丸めで、U2 の範囲外。
- **`DateKind` と `is_date_format`**: カスタム形式 40 万件（`y m d h s a p e g` の大小文字、`\ _ * " [ ] $ - ; + @` などを含む）で
  `date_kind(..).is_some() == is_date_format(..)` の食い違いは 0 件だった。`[s].00` と `[hh]:mm;@` は Elapsed、`yyyy;[h]` は 1 つ目の区画だけを見て Date、
  `0.0E+0` は None だった。
- **Journal**: DateTimeKind を同じ値で 2 回書くと 2 回目は R1 でスキップされる。kind を変えた書き込みは適用される。Duration も 2 回目はスキップされる。
  拒否（Elapsed、NaN、負の値、不正な IsoDate）は逐次経路と同じ discriminant になり、Journal の状態も変えない。どのシーケンスも settle（replay）の後で
  shadow のバイト列が変わらなかった。A1 に DateTimeKind を 2 回書いたあと値と `s` を元に戻すと、`changed_cells` は空になった。
  逐次経路と shadow の生のバイト列は dimension、キャッシュ、`fullCalcOnLoad` で違うが、`num` だけを書いても同じ差が出るので、既存の J1 の設計による（P は一致する）。
- **既存の setter**: `set_datetime` は `EnsureDate(None)` を経由する旧来の経路のままで、挙動は変わっていない。`write_cells_with_styles` の `None` スロットは
  「既定の style 要求を残す」意味に変わったが、既存の variant には style を要求するものが無いので、既存の挙動は変わらない。
- **`#[non_exhaustive]`**: crate の外（wasm、bindings/python）に `CellWrite` を網羅的に match している箇所は無い。Python binding の CI は ubuntu と windows で緑。

## Findings

### m1（Minor）: 組み込み 14/21/22/46 が `styles.xml` で再定義された workbook では、`DateTime` と `Duration` が `BuiltinNumFormatRedefined` で拒否される
- 根拠: `<numFmts><numFmt numFmtId="14" formatCode="yyyy/m/d"/></numFmts>` を足した workbook で `write_cells(Index(0), [A1=Number, B2=DateTime(d, Date)])`
  を呼ぶと `Err(BuiltinNumFormatRedefined)` になった（バイト列は同一）。21、22、46 を再定義しても、それぞれ Time、DateTime、Duration で同じ結果になる。
  同じ workbook で `set_datetime` は `Ok` になり、`NumFormat::DefaultDate` の代替（`yyyy-mm-dd` の id 164）を使う（`registry/styles.rs` の `num_fmt_id`）。
  新しい経路は `NumFormat::Builtin(21|22|46|14)` を直接要求するので、代替が無い。この拒否は ADR の U2 note にも PR 本文にも無く、テストも無い。
  U8 の Python binding は日時をすべて `DateTime`/`Duration` で書く（§11.4）ので、こうした workbook には日付を一切書けなくなる。
- 修正案: `DefaultDate` と同じように、再定義されているときは表のコード（`h:mm:ss`、`m/d/yyyy h:mm`、`[h]:mm:ss`、`yyyy-mm-dd`）を custom id として使う。
  あるいは拒否として U2 note に書き、Err ⇒ byte-identical のテストを付ける。どちらを採るかは owner/設計者が決める。

### m2（Minor）: Journal の `fields()` で新しい呼び出しを `&DATE` に割り当てていることを、どのテストも固定していない
- 根拠: 手で変異を入れた。`DateTimeKind(..) | Duration(_)` を `&CONTENT` に移すと NumFmt の key が記録されず、R3 の `style_sensitive` の判定からも外れる。
  それでも `cargo test -p ooxml-xlsx --lib journal` は 182 件すべて通った。挙動は現状で正しい。
- 修正案: `fields(&CellCall::DateTimeKind(..))` と `fields(&CellCall::Duration(_))` に `Field::Style(StyleGroup::NumFmt)` が含まれることを確かめるテストを足す。
  あるいは、style_sensitive な workbook で DateTimeKind を書いたときの key か seed を確かめる固定ケースを足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）
