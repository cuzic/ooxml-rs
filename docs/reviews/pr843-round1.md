# PR #843 round 1 — M2 P cell protection

Reviewer: Claude (Opus). Head reviewed: dc22b7ac.

## Verdict

Converged: no Blocker, no Major.

## Checked

- `CellCall::Protection` over the existing `StyleRequest::ProtectionOnly`, the same shape as
  `CellCall::Alignment` (fields → `StyleGroup::Protection`, `plan_call`, `apply_seq`, oracle
  tally). No new op design.
- `Journal::set_protection` is all or nothing via `style_cells`; the Rust test checks
  Err ⇒ byte-identical for a bad `s` and an unknown sheet.
- Read: `protection_from_node` refuses anything but unprefixed `locked`/`hidden` (fail closed);
  the binding and `_read.py` map it; the c1 unsupported list drops `Cell.protection`.
- `Protection`'s `Bool` coercion follows upstream's descriptor.
- `Font(underline="none")` → `None` matches upstream's NoneSet.

## Minor / nit

- n1: `cell_styles.rs` test: `assert_eq!(after.alignment, rows[2].clone().unwrap().alignment)`
  compares a value with itself; the `assert_matches!` on the next line is the real check.
