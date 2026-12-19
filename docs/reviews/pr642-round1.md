# PR #642 レビュー（Opus, round 1）

対象: impl/xlsx-journal-public-p @ e7d4beabeea0db110461054f97e60bf60109071b

## 結論（先に）
Blocker・Major は無い。公開 `Journal` の 10 メソッドはどれも既存の op（N・T・R・C1）を `append` に渡すだけで、
検証・適用・no-op 判定・replay は sequential の呼び出しと同じ経路を通る。拒否の順序を合わせる 2 つの前段の検査
（`tab_color_is`、`copy_sheet` の名前→`usize::MAX`）は、逐次呼び出しと違う結果になる入力をプローブで見つけられなかった。
Minor はテストの穴 2 つと Python 側の拒否順の揺れ 1 つ。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと（プローブ、コミットしない）
- `copy_sheet`: `Name("Nope")` + `position = usize::MAX`（両方 `#18446744073709551615`）、`Name("Nope")` + 不正な新名
  （両方 `InvalidSheetName`）、`Index(usize::MAX)`、大文字小文字の違う名前（同じ位置にコピー）で sequential と一致。
  `usize::MAX` の source は `copy_inputs` が `sheets.get` で空にするので Internal にならない。
- `set_defined_names`: 1 件目が不正名・2 件目が範囲外 scope の batch、`Some(u32::MAX)`、制御文字（`InvalidXmlChar`）で
  種類と文言が一致。
- `set_tab_color_attributes`: 同じキーの重複、`<&"` を含む値で一致（どちらも Ok、バイト一致）。前段の `tab_color_is` は
  `tab_color_call`（キー → guard → `sheet_pos` → kind）そのものなので、曖昧な名前も sequential と同じ文言で拒否する。
- 単一の op（名前、タブ色、印刷範囲、コピー）ごとに `Workbook::to_bytes` と `Journal::to_bytes` が**バイト一致**。
- P の op を含む prefix を残して後続の op を `truncate` すると、replay 後のバイトが truncate 前の prefix と一致。
- 他の open PR（#641, #497, #196）とファイルの重なりなし。

## Findings

### m1（Minor）: 一致テストは内容比較だが、実際にはバイトで比べられる
- 根拠: `same_as_sequential` に `wb.to_bytes() == j.to_bytes()` の検査を足して `p_ops_match_the_sequential_workbook` を
  回すと、全 op 列（コピー 2 回、テーブル改名を含む）でバイト一致した。今の比較（名前・シート・`read_range`・`tabColor`・
  table1.xml）は、比較していない part（`[Content_Types].xml`、rels、`app.xml`、コピー先シートの他の要素など）のずれを見逃す。
  また `tab_color` 比較は `sheet{i+1}.xml` を位置で引くので、コピー後は位置と part 名が一致しない。
- 修正案: `same_as_sequential` の先頭で `assert!(seq == jour)` を足す（今の内容比較は失敗時の診断として残してよい）。

### m2（Minor）: `copy_sheet` の付け替え条件の `position != usize::MAX` を消す変異が生き残る
- 根拠: 手書き変異 m2（下表）。`copy_sheet(Name("Nope"), "X", usize::MAX)` は sequential では位置の検査で
  `NoSuchSheet("#18446744073709551615")`、変異後の Journal は `NoSuchSheet("Nope")` を返すが、14 件の拒否ケースに
  `position == usize::MAX` の行が無い。
- 修正案: `p_refusals_are_the_sequential_ones_and_change_nothing` に `("copy a missing sheet to usize::MAX", |j| j.copy_sheet(SheetRef::Name("Nope"), "X", usize::MAX), …)` を足す。

### m3（Minor）: Python では、シートを位置で渡す・scope を名前で渡すと、Rust の Journal と拒否の順序が変わる
- 根拠（コード）:
  - `set_tab_color` / `set_tab_color_attributes` は `sheet_name(j, &sheet)?` で位置を先に名前へ解決する。
    `wb.set_tab_color_attributes(9, [("bogus", "1")])` は `NotFoundError`（NoSuchSheet `#9`）になるが、
    名前で渡した `wb.set_tab_color_attributes("Nope", [("bogus", "1")])` は Rust と同じく `MalformedFileError`。
    PR が Rust 側でわざわざ合わせた「キー → シート」の順が、Python の位置指定でだけ崩れる。
  - `set_names` は全 edit の名前 scope を call の前にまとめて解決する。`[("1bad", "1"), ("X", "1", "Nope")]` は
    `NotFoundError`、`[("1bad", "1"), ("X", "1", 9)]` は `InvalidInputError`（InvalidName）。scope の書き方で 1 件目の
    拒否が変わる。
  - どちらも `Err ⇒ byte-identical` は守られている（呼び出し前に止まる）。
- 修正案: 位置が範囲外なら名前解決をせず、Rust の呼び出しに「どのシートにも当たらない名前」を渡すのではなく、
  `index_in` の失敗を call の後ろへ遅らせる（`tab_color` は `"Nope"` 経路と同様に名前解決の失敗を保持して、
  `set_tab_color_attributes` がキー検査で先に落ちればそれを返す）。直さないなら、ADR-0031 P の note に
  「Python の位置指定・名前 scope はシート解決が先」と書く。

### n1（nit）: Python `set_tab_color(sheet)` は rgb を省くと色を消す
- 根拠: `#[pyo3(signature = (sheet, rgb=None))]`。Rust の `set_tab_color` は `Option<u32>` を必ず取る。引数の書き忘れが
  黙って削除になる。
- 修正案: `rgb` を必須（`None` は明示で渡す）にするか、そのままなら docstring に一行。

### n2（nit）: `P_REFUSALS` の 2 件（"missing column"、"copy to a taken name"）は例外の種類を見ていない
- 修正案: `kind` を入れる（Rust 側のテストでは種類が分かっている）。

## 手書き変異（PR の 2 つとは別、`journal/public.rs`、`cargo test -p ooxml-xlsx --all-features --test journal_public`）

| # | 変異 | 結果 |
| --- | --- | --- |
| m1 | `set_defined_names` が `comment` を捨てる（`comment: None`） | 落ちる（`p_ops_match_the_sequential_workbook`） |
| m2 | `copy_sheet` の付け替え条件から `position != usize::MAX &&` を消す | **生き残る**（→ m2） |
| m3 | `copy_sheet` の付け替え条件から `s == "#MAX"` を消す | 落ちる（`p_refusals_…`） |
| m4 | `set_print_references` が `titles` を反転して記録 | 落ちる（`p_ops_match_…`） |

Python 側の変異は回していない（CI の `python` ジョブ ubuntu は緑、windows はレビュー時点で実行中）。

## CI（レビュー時点、読んだだけ）
Python binding (ubuntu) ほか 9 件 pass。`test, clippy, codegen --check`、Python binding (windows)、libreoffice、
XLSX browser distribution は pending。マージ前に全緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）
