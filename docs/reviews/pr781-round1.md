# PR #781 レビュー（Opus, round 1）

対象: impl/opx-gr6-gw7 @ e444a14a5ebed426b5dc5d8a0f5cd49e9c103ada

## 結論（先に）
`set_active_sheet` の書き込み（view 0 の `activeTab`、`bookViews`/`workbookView` の生成、`select_tab` による `tabSelected` の付け替え）と、
セッション中の削除・移動・追加・非表示への追従は正しい。ただし getter が「`activeTab` を持つ最初の view」を読み、
ADR-0039 の note（「最初の `workbookView` の `activeTab`、無ければ 0」）・openpyxl・Excel・同じファイルの `remap_views` と食い違う（M1）。
また新しい barrier `SetActiveSheet` はどのランダム oracle の生成器にも入っておらず、oracle 4 に足した許可集合は一度も実行されない（M2）。
converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: `active_sheet` が最初の view ではなく「`activeTab` を持つ最初の view」を読み、`Ok` で別のシートを返す
- 根拠: `sheet_ops/mod.rs` `active_sheet` の `views.iter().map(|v| v[5].trim()).find(|v| !v.is_empty())`。
  `workbookView` が 2 つあり、1 つ目に `activeTab` が無く 2 つ目が `activeTab="2"` のファイルでは 2 を返す。
  - openpyxl 3.1.5: `WorkbookView.__init__` の既定が `activeTab=0` なので、`from_tree` で読んだ 1 つ目の view は
    属性が無くても `activeTab == 0`（`None` ではない）。`WorkbookPackage.active` は常に 1 つ目の view で止まり、0 を返す。
  - Excel も 1 つ目のウィンドウ（`activeTab` の既定 0）を開く。同じファイルの `remap_views_with` も
    `view.active_tab().unwrap_or(0)` を view ごとに読み、`first_active` には view 0 の値を入れる。
  - ADR-0039 post-acceptance note「§ 5, active sheet」と §7 G-R6 行は「最初の `workbookView` の `activeTab`、無ければ 0」。
  - 書き込みにも響く: 上のファイルで `set_active_sheet(2)` は `self.active_sheet()? == i` の早期 return で何も書かず `Ok`。
    Excel と openpyxl はシート 0 を開いたまま（黙った誤り）。
- 修正案: 1 つ目の `workbookView` の `activeTab`（無ければ 0、view が無ければ 0）を返す。上の 2 view のファイルで
  getter が 0、`set_active_sheet(2)` 後に 2 になるテストを足す。doc コメントと `.pyi` の「that has one」も直す。

### M2（Major）: `SetActiveSheet` がランダム oracle（oracle 1 の生成器、history の oracle 4 生成器）に無く、oracle 4 に足した許可が使われない
- 根拠: `SetSheetState` は `oracle1.rs` の `BGen::State`、`history.rs` の生成器（L438）、`history.rs` の固定ケース（L1084「sheet state」）、
  `narrow.rs` のセッション（ADR-0024 C6f follow-up 7。narrowed rebuild を `check_shadow` で確かめる）で回っている。
  `SetActiveSheet` は `oracle1.rs` に `barrier_name` を足しただけで、どの生成器も作らない。`allowed.rs` の
  `B::SetActiveSheet => active = true` と、その 4 つの許可（`bookViews`/`workbookView` の Create、`activeTab`、`tabSelected`）は
  一度も実行されない。この op は `set_sheet_state` と同じ `change.narrow`（全シート）と views-only の staging（`select_tab` →
  `commit_with_views`）を使う。この経路は PR #603 m1 の型（staging が `touched` から漏れる）で壊れた前例があり、
  replay・truncate・Rebase/Reopen での shadow 一致はランダム oracle にしか見えない。
  手書きテストは truncate 1 本（`public.rs`）だけ。
- 修正案: `BGen::State` と並べて `SetActiveSheet`（sheet 0/1、非表示シートへの拒否も出るように）を oracle 1 の生成器に、
  `history.rs` の生成器と固定ケースに 1 本、`narrow.rs` に `SetSheetState` と混ぜたセッションの step を 1 本足す。
  oracle 1 の「accepted kind」の一覧に `active_sheet` を入れる。

### m1（Minor）: 非表示シートの拒否が ADR note の「hidden の index はそのまま書く」と食い違う
- 根拠: note は「an index on a hidden sheet (upstream saves the index-th *visible* sheet; the layer writes the index as is)」と書く。
  互換層は「シート操作のたびに G-W7 で書き戻す」設計なので、`wb.active = 2`（upstream は整数なら hidden でも受ける）の後のシート操作で
  `InvalidSetting` を受ける。拒否自体は安全側（無変更、テストあり）。
- 修正案: 互換層（C 系）で hidden の index は書き戻しをとばす、と ADR-0039 の note と §10 の行を直す（native はこのままでよい）。

### m2（Minor）: `mc:AlternateContent` の中の `bookViews`/`workbookView` を拒否しない
- 根拠: 同じ要素を書く `set_workbook_views`（`layout.rs`）は `refuse_alternate_content` で拒否する。`set_active_sheet` は
  `get_or_insert::<BookViews>` と `insert::<WorkbookViewElement>` を直に呼ぶので、AC で包まれた `bookViews` があると 2 つ目を作りうる。
  実ファイルではまず無い。
- 修正案: `set_workbook_views` と同じ 2 つの `refuse_alternate_content` を先頭に置き、`Err ⇒ byte-identical` のテストを 1 本足す。

### n1（nit）: `pub(crate) mod allowed` はテスト 1 本の `allowed::part` のためだけ
- `tests` は `cfg(test)` なので害は無い。`public.rs` のテストは `zip` を直接読むか、既存の `pub(crate)` のテスト用ヘルパに寄せてもよい。

## 補足（指摘ではない）
- `bookViews` は `get_or_insert`（`ChildOf` の slot 順）で入るので、`workbook.xml` のスキーマ位置は正しい。
- `tabSelected`: `select_tab` は全 worksheet を回り、active 以外の全 `sheetView` から外し active の view 0 に付けるので、
  グループ選択や 2 枚選択は残らない（lead 決定どおり）。`activeTab` が既に i のときの早期 return はグループ選択をそのまま残すが、「as stored」の範囲。
- `Err ⇒ byte-identical`: 名前・範囲外・hidden の 3 拒否に Rust テストあり。Python は名前・範囲外のみ。
- 他の open PR: #779（G-W5）が `journal/op.rs`、`journal/public.rs`、`bindings/python/src/workbook.rs`、`_native.pyi` に触る。後に入る方で衝突解消が要る。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）
