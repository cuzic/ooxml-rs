# PR #947 review round 1

対象: test/openpyxl-934-known-diff-kept-rows @ a0da009baf1a94e820a01b364cb4fe4866bc14d8

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

- The case reaches the #933 rule: row 3 carries `ht`, `delete_cols(2)` removes its only cell, the row stays and counts in `max_row`/`dimensions` (ours 3 / `A1:A3`, upstream 1 / `A1:A1`).
- The entry cites upstream `worksheet.py` `max_row` and `calculate_dimension`, both driven by `_cells`; the expected keys match the recorded values.
- Scoreboard regenerated: known 62 → 63, fail 0. Test/doc-only change; CI's Python job runs the harness.
