# PR #196 — Claude Opus review, round 3

Reviewed head: `ea3c1dc`. ADR-0025 revision 4, Proposed.
This file records the validated read-only CoCla review. Finding IDs are assigned in review order.

ADR-0025 rev 4 (PR #196, head ea3c1dc), diff f2526cf..ea3c1dc. Every round-2 item is resolved in the text. M1: §2.2 names B-ja-A4 (and the B-ja-styles copy) as the source of the grid, tab stop, character spacing, docDefaults, headings and TableNormal. §4.1, §4.2 and §5.2 now show PENDING-M1/M2 values from B-ja-A4, with §11.1-11.2 as comparison evidence. The decision is recorded under its own '## Recorded owner decisions' heading. m1: anchored and empty baselines per option set are defined, and refusals pick the matching one. m2: D7 now states the expected None for the complex-script slots (no Arab entry, empty a:cs), and §9 tests that and the tag serialization. m3: B-en-Letter is pinned to English (US) as the sole editing language with an untouched template. m4: the literal table seed (tblPr, tblGrid, a p in each tc) is byte-spliced before the body sectPr; insert_rows(at 1, count 1, RowTemplate::Above) matches tables.rs:55-61 and :450. m5: East Asian tags without a script entry are recorded in §6 and §13. n1, n2: revision references and the heading are fixed. New: 1 Minor (the §8 'offline' XSD validation cannot resolve the xml-namespace import that wml.xsd:21 needs without a pinned xml.xsd) and 1 nit (the NoList basis still says en-US). §11.4 is a structural observation only: Word opened both hand-authored probes read-only, the inputs stayed unchanged, and the sectPr-only body was presented as one paragraph. That supports W2 but does not verify the final template, the repair/compatibility UI, typing or saving. Not Accepted: the saved B-ja-A4 and B-en-Letter references (to fill every PENDING-M1/M2/M3), the final template with its XSD run, and W1-W7/L1-L2 remain outstanding.

## Findings

### m1 — minor (470-471 (§8), 766-776 (§11.4))

§8 still says each template part is validated against the bundled Transitional XSDs 'offline'. wml.xsd:21 (and shared-math.xsd:13) import http://www.w3.org/XML/1998/namespace with no schemaLocation, and reference/ has no xml.xsd. §11.4 had to resolve it with the W3C schema in scratch (sha256 recorded). As written, the §8 run either fails or fetches from the network.

Name the §8 input: the W3C xml.xsd pinned by the §11.4 sha256 and supplied through a local XML catalog or a wrapper schema with an explicit schemaLocation, run offline. Or vendor it under reference/ with its licence note. Record the hash check in the PR.

### n1 — nit (272)

The NoList row still gives its basis as 'default numbering style in the en-US Flat OPC'. Every other measured style row now points at B-ja-A4.

Change it to 'B-ja-A4 (PENDING-M2); §11.2 en-US is comparison evidence'.

## Verification

- Read docs/reviews/pr196-round2.md and the diff f2526cf..ea3c1dc (2 commits), including the new §11.4
- Checked every round-2 item against the revised lines (§2.2, §4.1-4.2, §5.2, §6, §9.5-9.7, §11 inputs, §13, D7, owner decisions)
- Checked tables.rs:55-61 (RowTemplate::Above) and :450 (insert_rows signature), and effective.rs script_for_language for the stated None results
- Checked reference/ecma-376-transitional-xsd/wml.xsd:21 and shared-math.xsd:13 (xml namespace import, no schemaLocation, no xml.xsd bundled)
- Read-only: no builds or tests; nothing edited, posted, pushed or merged
