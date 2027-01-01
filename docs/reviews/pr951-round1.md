# PR #951 review round 1

対象 head: c778db2a

## 結論

Blocker 0、Major 0。収束。

## 確認したこと

- `scan()` は BOM（`FF FE` / `FE FF`）を XML の読み取りより前に判定し、`scan_text` に渡す。part は書き換えない。
  `scan_grid_part` の近道は BOM 付きの part を `scan` に回すので、grid 編集でも同じ経路を通る。
- 新しい拒否のテストは 2 本（`rename_sheet` と `insert_rows`）。どちらも LE と BE の両方で、`to_bytes() == input` を確かめている。
  シートに言及しない UTF-16 の part が編集を止めないことも確かめている。
- 作者の報告では、2 本とも origin/main では拒否の assert で落ち、修正後は通った。
- 拒否の location の文言を「a part scanned as text」に変えた。旧文言を比べているテストやバインディングは、リポジトリ内に無い（`git grep` で確認）。
- `app_xml.rs` の書き換えは、PR #924 の注 1 と同じ理由で等価。`phase3_appxml` が通る。
- ADR-0009 の post-acceptance note に、新しい拒否を記録してある。

## Minor / nit

- m1（follow-up）: PR #924 は M10（`mod.rs` の `sheets` 条件）を等価と判定したが、この PR で反例が見つかった。
  どのシートからも参照されない worksheet part が、子要素をまたいでシートに言及している場合（`Da<x/>ta!A1`）。
  - main では `closed_world_scan` が見落とし、`Ok` になる。
  - 条件を外すと `collect_registered_formulas` が拒否する。
  コードは残した（正しい判断）。孤立した part の中の言及なので実害は小さいが、どちらの挙動に揃えるかは follow-up の Issue で扱う。
