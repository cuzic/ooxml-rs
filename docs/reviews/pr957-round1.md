# PR #957 review round 1

対象 head: 855db597

## 結論

Blocker 0、Major 0。収束。

## 確認したこと

- 変更は `rewrite_registered_formulas` の kind の判定 1 行。worksheet の content type を持つ part は、どのシートから参照されているかに関係なく `PartKind::Worksheet` として読む。
- 分かれていない普通の言及は、先に走る `closed_world_scan` がこれまでどおり拒否する（PR #924 の注 2）。そのため、この変更で参照されない part が書き換わる経路は増えない。増えるのは、分かれた言及を拒否する経路だけ。
- テストは `rename_sheet` と `delete_sheet` の両方で、拒否と `to_bytes() == input` を確かめている。作者の報告では、main では rename が `Ok([])` を返して落ち、修正後は通る。
- ADR-0009 の post-acceptance note に、新しい拒否を記録してある（owner 承認済み）。

## Minor

- m1（follow-up 候補）: `table_rename.rs` も「ブックのシートか」で worksheet かどうかを決めている。同じ入力を見落とすかは確かめていない。
  孤立した part の中の言及なので、急ぎではない。
