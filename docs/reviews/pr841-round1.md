# PR #841 round 1 — M2 G GradientFill

Reviewer: Claude (Opus). Head reviewed: 2cbdad22.

## Verdict

Converged: no Blocker, no Major.

## Checked

- Write reuses the existing Journal `Fill::Gradient` path (no new op); the binding only maps
  `{degree|path, stops}` and leaves validation to the Journal.
- Refusals: Python-side (`UnsupportedFeatureError`) and Journal-side (`RefusedError`) both
  covered by `test_refused_gradients_change_nothing` with a byte comparison.
- Read: `_read.py` builds `GradientFill`/`Stop` from the native read; the S-R refusal test now
  checks the read instead.
- Constructor rules (equal spacing, no mixing, duplicate position, type values) follow upstream.
- §10 rows added for the stricter stop/degree rules and the hex-case difference.

## Minor / nit

- m1: u15 stays known because of the uppercase hex in `Side(color="ff0000")`, not the gradient.
  The ADR's estimate counted u15 as removed by G; the #835 closing count should say so.
  Not fixed here (native writer normalisation; a separate change if wanted).
- n1: the agent noticed `==` between two read style values differs from upstream (upstream
  compares by identity in some paths). Not gradient-specific; not acted on.
