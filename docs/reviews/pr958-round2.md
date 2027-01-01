# PR #958 レビュー（Opus, round 2）

対象: fix/journal-939-truncate-note-anchor @ 6f98317f2af302f7357c2385f584a2fc7e7fc4eb

## 結論（先に）
M1 は解消した。c121 の解除が pytest・compat・ADR-0039/0041 にそろって記録され、c121 を前提にした記述はもう残っていない。
m1 の主張（「`FmlaLink` は現在の bytes から書き換えられる」）は事実と違う。L42 は帯の経路でも move の経路でも `StructureBlocked` で拒否され、
拒否は保存位置に依存しない（プローブで確認）。そのため結果は問題ないが、テスト名と ADR の note の一文が誤っている（Minor 2 件）。
converged: yes（Blocker 0 / Major 0）。ただし PR は main と衝突していて、6f98317f では CI が走っていない。マージ前に main の取り込みと CI の全緑が要る。

## 前ラウンドの解消状況
- M1: 解消。`test_a_note_added_since_the_last_save_does_not_block_a_move` は、move が通ること、Z9 の note が残ること、
  先に保存した双子と同じバイトになることを確かめる。`known-differences.toml` から c121 を削除し、`docs/compat/openpyxl.md` では c121 が pass
  （111/61/1/0）になった。c115 と c121 のコメント、ADR-0039 § 10 の行と note、ADR-0041 D4 の「Lifted by #958」と #939 note も直った。
  帯の経路の挙動変更（範囲外の session note があっても挿入削除が `PartNotEditable` にならない）も両方の ADR に書かれている。
  残りを `c121|since the last save|unsaved note|PartNotEditable` で bindings/python・docs/compat・ADR-0039/0041・`crates/ooxml-xlsx/src` から探した。
  c121 を前提にしたものは見つからなかった（`PartNotEditable` の残りは、無関係な拒否と errors.rs の対応表だけ）。
- m1: 挙動は問題ない（下の m3・m4）。入力の VML（既存の note とフォームコントロールの `FmlaLink Data!$A$5`）に session note（H9）を足した一時テスト（未コミット）:
  - `insert_rows(0, 1)`（新テストと同じ）は、保存なし・保存ありとも `StructureBlocked { vmlDrawing1.vml, "FmlaLink" }`。
  - `move_range(A5, rows=1)` も、保存なし・保存ありとも同じ `StructureBlocked`。拒否の前後で保存バイトは同一。
  replaced の part から `Planner` の編集が出て `Change::doc` → `xml_part` で `Package` エラーになる経路には、L42 では届かない。ほかに届く行も見つけていない。
- m2: 解消。`a_row_and_column_delete_outside_a_session_note_do_not_depend_on_a_save` は通り、note の位置（F9 → D7）も確かめている。

## Findings

### m3（Minor）: ADR-0041 の #939 note が「`Change::doc` も replaced の part を bytes から読む」と書くが、コードは変わっていない
- 根拠: `docs/adr/0041-xlsx-move-range.md` の #939 note「`objects` and `Change::doc` now read a replaced part's current bytes」。
  `crates/ooxml-xlsx/src/sheet_ops/mod.rs` の `Change::doc` は今も `pkg.xml_part(part)` を使い、replaced の part では失敗する。この PR で変わったのは `objects` の解析だけ。
- 修正案: 「`objects` reads …」だけにする。`Change::doc` を直すなら別の PR で、テストを付けて行う。

### m4（Minor）: `a_fmlalink_in_the_vml_of_a_session_note_is_rewritten_as_after_a_save` は書き換えを確かめていない
- 根拠: 上のプローブのとおり、両方の実行が `Err(StructureBlocked "FmlaLink")` になる。`if fresh.0.is_ok() { … "Data!$A$6" … }` は実行されない。
  確かめているのは「拒否が保存位置に依存しない」ことだけで、名前・doc コメント・PR 本文の「rewritten」は誤り。
- 修正案: テスト名とコメントを「refused alike before and after a save」にし、`assert_matches!(fresh.0, Err(..StructureBlocked..))` で拒否を固定する。
  move の経路（`move_range(A5, 1, 0)`）の行も足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）。マージの前提: main の取り込み（現在 CONFLICTING）と、取り込み後の CI（特に Python binding）の全緑。
