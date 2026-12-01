# PR #251 Opus review, round 1

対象: fix/xlsx-grid-absolute-anchor @ fbef2cdc195d7e5b859bc53bbb5de339d7e66386
converged: yes

Validated read-only Claude Opus review, job 18221344-690f-4f45-a279-3138929c1c5e.

PR #251 (head fbef2cdc, one commit on #246's exact head 518f3aa9, base branch impl/xlsx-grid-two-cell-anchor) has no Blocker, Major or actionable Minor, and one nit. The token-whitespace rule is limited to direct children of xdr:wsDr. check_object takes a new direct_drawing_child flag, which callers set only when the parent is wsDr (the recursion passes node.is(DRAWING_ROOT)) or for the direct anchor in drawing_anchors. Trimming applies only to local == twoCellAnchor. Anchors inside mc:AlternateContent are reached with the flag false and keep exact-match classification, so the wrapped-anchor policy is unchanged. oneCellAnchor and editAs=oneCell are unchanged, and the movable twoCell path from #246 is untouched. The new test checks that native xdr:absoluteAnchor and an editAs=' &#x9;absolute&#xA; ' twoCellAnchor both survive row and column insert and delete: no drawing entries in rewritten, every part except the sheet L1-identical, and drawing text equal to the original. The PR body reports the padded case fails with StructureBlocked on the parent #246 head, which serves as the exact-match mutation evidence. Files are within #250's allowed list. CI was mostly in progress at review time.

No required pre-merge changes.

## n1 (nit)

crates/ooxml-xlsx/src/sheet_ops/grid/features.rs Planner::drawing_anchors (`anchor.attr(attr("editAs")).map(str::trim)`, from #246) vs check_object (`trim_ascii`, this PR)

The two classifiers trim different character sets. str::trim strips Unicode whitespace such as U+00A0 and U+2003, while trim_ascii and xsd:token strip only XML whitespace. editAs='\u{A0}absolute' fails closed: drawing_anchors routes it to check_object, which does not trim U+00A0, so the markers are checked and an affected anchor is refused. But editAs='\u{A0}twoCell', an invalid value under xsd:token, is classified as movable by drawing_anchors and its markers are rewritten. That comes from #246's code, not this PR, and needs a non-XML-whitespace character in a schema-invalid file. Using trim_ascii (or an explicit XML-whitespace trim) in both places would make the token rule consistent.
