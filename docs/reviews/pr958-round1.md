# PR #958 レビュー（Opus, round 1）

対象: fix/journal-939-truncate-note-anchor @ 2d6d38920a7d950c513d04a8c77e826231a66ca3

## 結論（先に）
原因の特定は正しい。#939 item 2 の症状（`build` の "accepted => replays"、`note anchor deletion`）を修正前の main で決定的に再現でき、
修正後は保存位置に依存しなくなった。ただしこの修正は ADR-0041 D4 の既知の制限（c121: 前回の保存以降に足したノートがあるシートの
`move_range` は `PartNotEditable`）を解除するもので、それを固定していた pytest が CI で落ちている（Python binding ジョブ両 OS）。
文書と compat の期待値も古いまま。converged: no（Major 1）。

## 前ラウンドの解消状況
初回。

## 確認したこと
- **原因の再現（問 1）**: 一時テスト（未コミット）で、`AddNote(A1)`、`move_range A1:A12 → +6 列`、行削除（20 行目）、
  列削除（at 7, count 2）を、保存なし・各 op の後に 1 回保存、の全パターンで比べた。修正前（`b4d4e9d7` の features.rs）:
  - 保存なし: move = `PartNotEditable`（comments1.xml）。後続の行削除・列削除も `PartNotEditable`。
  - note の後に保存: move = Ok、行削除 = `PartNotEditable`、列削除 = `StructureBlocked { vmlDrawing1.vml, "note anchor deletion" }`。
  - move の後に保存: move = 拒否、行削除 = Ok、列削除 = Ok。
  run が「move の後に保存」の順で進み、oracle 8 の `build` が「note の後に保存」で組み直すと、run が受けた列削除を
  `journal_structural(..).expect("accepted => replays")` が落とす。issue の最小形（note op → move → 行削除 → 保存 → `delete_cols(7,2)`）と一致する。
  ほかに、2 回の move、move 先に note があるケース、範囲外の note、note + image でも、修正前は保存位置で結果が変わった。
  修正後（PR head）は 12 ケースすべてで、全保存位置の結果と保存バイトが保存なしの実行と一致した。
- **"comment deletion" 変種（問 4）**: `comments/grid.rs:301`（note のセル自体が削除帯に入る）と `:328`（VML のアンカーだけが入る）は、
  同じ仕組み（run と rebuild で move の受理が分かれ、移動した note の位置が変わる）から出る。この修正で両方とも解消する。
- **読む bytes の形（問 2）**: replaced の part は comments/VML のいずれも `read_part` で現在の bytes を読んで解析する。
  これは帯の経路の `plan_note_grid`・move の `plan_note_move` と同じ。move の下で comments の `ref` と VML の `Row`/`Column`/`Anchor` は
  `Planner::scan` では編集されず（`note_move` が担う）、`note part also rewritten` の照合もそのまま働く。image・table のケースは修正前後で変わらない。
- **Err ⇒ byte-identical（問 3）**: 一時テストで、拒否された op ごとに、その前後の保存バイトが同一であることを確認した（全ケースで成立）。
  `objects` の失敗は `self.commit` の前なので、`change` は捨てられる。
- **full mode**: `OOXML_FULL_ORACLES=1` の `journal::truncate::` を PR head で 1 回回し、全件通った（29 passed、うち 1 件は一時プローブ、761 s）。seed を捕まえていないので、確率的な再発の有無は上の決定的な再現で判断した。
- **回帰テストと変異（問 5）**: 修正を戻すと `a_move_over_a_session_note_does_not_depend_on_an_earlier_save` は落ちる（確認済み）。

## Findings

### M1（Major）: 既知の制限 c121 が解除されたのに、それを固定していた pytest・compat の期待値・ADR の note が古いまま（CI 赤）
- 根拠: CI run 53094375585 の Python binding（ubuntu / windows）が
  `tests/test_openpyxl_compat_mr.py::test_a_note_added_since_the_last_save_refuses_every_move_unchanged - Failed: DID NOT RAISE RefusedError` で落ちている。
  同じ挙動を前提にしたものが残っている:
  `bindings/python/tests/openpyxl_compat/known-differences.toml` の `c121_move_unsaved_note`（`"record|0|move" = "refused"`）、
  `corpus/own/c121_move_unsaved_note.py` と `c115_move_hyperlink_note.py:17` のコメント、
  `docs/compat/openpyxl.md` の c121 行、ADR-0039 § 10 の c121 行（L653）、ADR-0041 Delivery 4 note の「Limit found」（L447）。
  また帯の経路も変わった（修正前は、影響しない note があるだけで行・列の挿入削除が `PartNotEditable` になる場合があった。上の再現の「note の後に保存」の行削除）。
  公開の挙動変更なので ADR の post-acceptance note が要る（AGENTS.md「新しい公開 API・拒否・挙動変更は…記録する」）。
- 修正案: pytest を「保存前でも move が通り、保存後と同じバイトになる」に書き換え、c121 を known-differences から外して（upstream と一致するなら）
  compat の期待を更新し、c115 のコメント、`docs/compat/openpyxl.md`、ADR-0039 § 10、ADR-0041 D4 note を直し、
  ADR-0041 に #939 item 2 の note（replaced の note part を bytes で読む。move と帯の経路の保存位置依存を解消）を足す。

### m1（Minor）: replaced の part に `Planner` の編集が出ると、まだ保存位置に依存し、エラーの種類も変わる
- 根拠: `features.rs` の最後の分岐 `planner.edits.rewrite(change.doc(&mut wb.pkg, &name)?)` は `Package::xml_part` を通るので、
  replaced の part では `Error::Package("... was replaced and cannot be parsed in place")` になる。
  例: 既存の VML（フォームコントロールの `FmlaLink` あり）を持つシートに note を足すと VML が replaced になり、`FmlaLink` を書き換える
  move・挿入削除は、保存前は `Package`、保存後は受理（または `note part also rewritten`）になる。修正前の `PartNotEditable` より
  「malformed package」と読めて紛らわしい。拒否なので Err ⇒ byte-identical は保たれる。プローブでは再現させていない（コードの読み）。
- 修正案: replaced のときは解析済みの `doc` を `change.docs` に入れてから `rewrite` するか、少なくとも `PartNotEditable` に揃える。follow-up でよい。

### m2（Minor）: 回帰テストは move の経路だけ
- 根拠: 同じ修正で帯の経路（影響しない session note がある状態の行・列の挿入削除）も保存位置に依存しなくなったが、そのテストが無い。
  issue が求めた「seed を `proptest-regressions/journal/truncate.txt` にコミット」も無い（決定的なテストで代えた旨は PR 本文にある）。
- 修正案: 既存テストに、move の後の行削除を保存あり・なしで比べる行を 1 つ足す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）
