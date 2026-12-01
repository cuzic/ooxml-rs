# PR #182 レビュー（Opus, round 2）

対象: fix/xlsx-ej-oracle1-style-content @ 6b9a85ba6e463c85db14c704bcf1618340e1d291

## 結論（先に）
converged: yes。round 1 の M1 と M2 は、挙動のうえで解消している。
新しいセルの規則は `plan_cell_writes` の 1 か所にあり、公開されているセル作成経路はすべてここを通る。
wasm アダプターは `write_cells` に委譲し、Python バインディングにはセル書き込みが無い。
単発 setter、`write_cells`、`write_cells_with_styles`、数式、リッチ文字列、ハイパーリンクの text は、どれも同じ結果になった。
Journal の R1/R2 は、fixed_46〜50、一時的に足した変種 11 件、`OOXML_J0_CASES=1000` の oracle 1 のすべてで一致した。
新しく見つけたのは Minor 1 件と nit 1 件だけ。

## 前ラウンドの解消状況
- M1: 解消。行 6 に xf 1（`customFormat`）を設定し、まだ無いセルに書き込んだ。
  - 次の書き込みは、どれも `s="1"` になった: `set_number` / `set_string` / `set_string_inline` / `set_formula` /
    `set_formula_with_result` / `set_error` / `set_rich_string` / `set_rich_text` / `set_bool`、
    `set_array_formula` のアンカー、`set_shared_formula` の master と member、
    `write_cells`（`Number`、`Clear`）、`write_cells_with_styles(&[None])`、
    `set_hyperlink(text: Some)`。
  - 何も作らないもの: `ClearValue`、`RemoveFormula`、text なしの `set_hyperlink`、`clear_value`。
  - 明示したスタイルはそのまま適用された: `Some(2)` → 2、`Some(0)` → 0、`set_style_index(0)` → 0。
  - 保持型の操作は既定から始まった。
    - `set_datetime` は bold と日付の新しい xf になった。
    - `set_font` は Font 全体を置き換える仕様なので、結果は italic の xf になった。
    - `set_number_with_format` は `Format` の仕様どおり、既定のスタイルから始まった。
  - 行と列の両方に既定があるときは、行が勝つ（`s=1`、Excel と同じ）。
  - `customFormat` が無く `s` だけある行は無視され、列の `style` が使われる。
    `customFormat="0"` なら `s` は書かれず、`"true"` なら行が勝つ。
- M2: 解消。`reset_merge_follower_styles_resets_an_existing_s_less_follower` が通る
  （C6 は `s` 無し、D6 は `s="0"`。どちらも 1 になり、E6 は無いまま）。
  range.rs の `continue` を外したことで、`s` の無い既存のフォロワーも `cell.style_index()`（= 0）で比べられる。

## Findings

### m1（Minor）: 範囲外の行・列の既定が、新しいセルの `s` にそのまま写される（`Ok` で範囲外の参照）
- 根拠: 使い捨てのプローブで、cellXfs が 3 件のブックに次の XML を入れた。
  - `<row r="6" s="99" customFormat="1"/>` か `<col min="2" max="2" style="99"/>` を置き、
    B6 に `set_number(1.0)` すると `Ok` で `<c r="B6" s="99">` を書く。
  - 同じセルに `set_datetime` すると `DanglingReference { table: "cellXfs", index: 99 }` で拒否され、出力はバイト単位で同一。
  - round 1 より前の `set_number` は `s` を書かなかった。
  - 入力の行・列がすでに範囲外を指しているので、新しく壊すわけではない。そのため Minor とした。
    ただし、書き込みの経路によって `Ok` と `Err` が分かれている。
- 修正案: `missing_cell_style` の値が cellXfs の件数以上なら書かない（0 と同じ扱い）か、
  `set_datetime` と同じく `DanglingReference` で拒否する。どちらにしても Err ⇒ byte-identical のテストを付ける。

### n1（nit）: ADR 注記の規則 1 に `Clear` が書かれていない
- `CellWrite::Clear` は、まだ無いセルを空のセルとして作り、そのとき既定を `s` に書く。
  PR 本文にはこのことが書いてあるが、ADR-0024 の注記では「a setter or `write_cells`」とだけあり、
  Clear が含まれることも、`ClearValue` / `RemoveFormula` / StyleOnly が除外されることも読み取れない。

## 確認したこと（問題なし）
- `OOXML_J0_CASES=1000 cargo test -p ooxml-xlsx --lib journal::tests::oracle1`: ok（2 passed、108.9 s、新しい seed は無い）。
- `journal::tests::fixed` の 50 件が通る。一時的に足した変種 11 件（コミットしていない）も、各ステップで Pair が一致した。
  - `ClearValue` → `num` → `DateTime`
  - `num` → `ClearValue` → `num` → `Font`
  - 無いセルへの `StyleIndex(0)` → `num` → `DateTime`
  - 列の既定の下での `Font` → `num` → `NumFormat`
  - `String` → `StyleIndex(0)` → `RichString` → `DateTime`
  - `Formula` → `RemoveFormula` → `Fill`
  - `DynamicFormula`
  - `NumberWithFormat` → `DateTime`
  - `Bool` / `Error` / `StringInline` / `NamedStyle`
  - `write_cells`（`Formula` / `ClearValue` / `RemoveFormula`）→ `num`
  - `num` ×2 → `ClearValue` → `StyleIndex(0)` → `num`
- Err ⇒ byte-identical: 次の 2 つは、どちらもバイト単位で同一だった。
  - 新しいセルを含む `write_cells` バッチで、後ろのセルが `InvalidFormula`。
  - `write_cells_with_styles` の 2 つ目が `StyleIndexOutOfRange`。
- `cargo test -p ooxml-xlsx --lib`（416 件）と `phase2_review1` / `edit` / `phase2_part2` が通る。
- ストリーミング書き出し（`encode_cells*`）は状態を持たないエンコーダーで、`s` は呼び出し側が明示する。
  そのため、この規則の対象外とした。
- 他の PR との干渉: #197 と #187 が `src/edit.rs` に、#187 が `src/range.rs` に触れる。
  どちらも `plan_cell_writes` の該当行と `reset_merge_follower_styles` には触れていない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）
