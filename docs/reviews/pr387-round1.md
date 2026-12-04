# PR #387 Opus review round 1

- 対象: fix/docx-positioned-paragraph-depth @ 49a97378c1ba5bc771ce86c04666467de54578ab
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 1
- Review provenance: validated read-only Opus job `01a23cf0-4c5d-7f41-866a-f984420fed33`.

The depth check fits the Accepted ADR-0011 preflight contract. Existing
neighbour, style, copy and outer placement checks retain priority. The
review verifies exact-limit success, byte-identical refusals and the
shallower/stricter boundary mutation results. It also verifies clean
merge trees for both earlier Word PRs.

Optional n1 is an isolated LikeNeighbour test with paragraph properties
present on the anchor. The new check is independent of the detached copy.
