# PR #355 Round 1 — Opus

- 対象: fix/xlsx-smallest-custom-numfmt-id @ 710c2addf31951f80c38773025e84727658e154c
- Base: 97656e05b1c4f53daf2e07ff49023c438ef07f5d
- converged: yes
- Blocker 0 / Major 0 / Minor 0 / Nit 0

The exact-form eligibility check establishes that all definitions of an ID
carry the same code before moving to a smaller option. The reviewed
counterexamples confirmed that ambiguity, a missing code and compatibility
branches preserve the first-entry choice. Forward lookup and DXF priority
are outside the changed selection rule.
