# PR #408 Opus review round 1

- 対象: fix/xlsx-image-editas-token @ 3d90a96ebd664d551deae040dd550b4bac47259f
- Blocker 0 / Major 0 / Minor 0 / nit 1
- converged: yes

R1 converged: Blocker 0 / Major 0 / Minor 0 / nit 1. The reader now classifies editAs with the generated EditAsValues::parse (XML-whitespace trim, exact match), defaults a missing attribute to TwoCell and keeps every other value Unresolved. The change stays in position() plus one public test, which covers the agreed cases, the AlternateContent wrap and byte identity after images(). The only gap is the agreed record of the reader rule (ADR-0017 note or PR body), which this commit does not add.

- n1 (nit, docs): the agreed scope asks to record that editAs is read as xsd:token in an ADR-0017 post-acceptance note or the PR body. The commit has no ADR note and no PR exists yet; put one sentence in the PR body

n1 is addressed in the PR body, which records the xsd:token readback rule.
