# PR #246 Opus review, round 1

対象: impl/xlsx-grid-two-cell-anchor @ 518f3aa99cec35c38bad4c182ca1b161a6042ace
converged: yes

Validated read-only Claude Opus review, job 5d820659-f8f8-41ee-a06d-21d5763fca88.

PR #246 (head 518f3aa9, matching the remote; base fea97b1a; #244, ADR-0018 §3.6.3 L44) has no Blocker or Major and no actionable Minor; there are two nits. It touches only the files #244 allows. Scope matches: drawing_anchors moves only direct xdr:twoCellAnchor children of an xdr:wsDr root, with editAs omitted or twoCell (trimmed), in a drawing that the edited sheet references through the drawing relationship and that no other sheet references (aliases canonicalized through Package::part_name). Every other child (oneCellAnchor, editAs=oneCell or absolute, mc:AlternateContent wrappers) goes through the existing check_object refusal. Inserts move each marker by the cell rule, so an insert inside an anchor stretches it. A partial delete clamps the deleted marker to band.at and clears that axis's offset only when it is not already 0. When both markers are in the band, the edit returns ObjectInDeletedRange during planning, before apply. Grid limits go through band.after and return ShiftOffSheet. Edits are recorded only for changed coordinate and offset nodes, so locality holds. Tests cover insert and stretch on both axes with exact XML and changed-part locality (including another sheet's own drawing), same-session consecutive edits plus reopen and inverse edits, one-edge clamps, a both-edge refusal after an earlier anchor has already been planned (byte-identical), wrapped, oneCell and alias-shared refusals, and the grid limit. The Python mapping is added to the error table and samples. CI was mostly in progress at review time.

No required pre-merge changes.

## n1 (nit)

crates/ooxml-xlsx/src/sheet_ops/grid/features.rs Planner::drawing_anchors (parse: field.text().trim().parse::<u32>())

Rust's u32 FromStr accepts a leading '+', so a malformed <xdr:row>+5</xdr:row> is treated as 5 and rewritten as a canonical integer when it moves. ST_RowID/ST_ColID are xsd:int, which does allow a leading '+', so this is valid-input handling, not a defect. It is noted only because the rewrite normalizes the touched node's text, which the PR already accepts for moved values. No action is needed unless strict byte-preserving of unmoved markers matters; unmoved markers are not rewritten (next == index).

## n2 (nit)

crates/ooxml-xlsx/src/sheet_ops/grid/features.rs Planner::drawing_anchors (clamp when only from is in the band)

Following the ADR's marker-based rule, a delete that covers every row an object occupies is not refused if to sits at the first row after the band with offset 0. Example: from row 3 offset 0, to row 4 offset 0, delete_rows(3,1). from clamps to (3,0) and to shifts to (3,0), leaving a zero-height anchor. Excel would delete or collapse the object. This is exactly what ADR §3.6.3 specifies ('both markers in the deleted rows'), so it is not a defect. If the owner wants the refusal to cover objects that become empty, that is an ADR question, not a PR fix. Similarly, malformed input with from > to is clamped without validation.
