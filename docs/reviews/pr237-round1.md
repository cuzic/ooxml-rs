# PR #237 review round 1

Claude Opus reviewed head `4c6f17b7` under ADR-0007 §8.2. This is a validated read-only herdr-cocla review.

PR #237 (head 4c6f17b7, base eb43f3c9, ADR-0007 §8.2, #235) has no Blocker or Major, based on code reading; per the task I did no scratch compilation. The filtered shape comparison drops the skip names from both sides (names, sdk_names, emptied slots, child_names) and compares the full shape, so attributes, completeness, slot order, choices, types and limits are all checked. The generator rejects duplicate pairs, self-pairs, non-detachable entries, repeated skips and skips that are not children. It emits RunProperties: SameType<ParagraphMarkRunProperties> with 8 REQUIRED_SKIP QNames. Both detach modes check REQUIRED_SKIP before copying. All three move entry points (check_move_in_by, move_in_by, move_in) refuse a pair with required skips before planning, so a move cannot bypass the guard. Existing pairs get the default empty list, so exact behaviour is unchanged. Two nits: a latent move direction gap for explicit rules between entries that share a complex type, and tests covering only move_in.

## Findings

### n1 (nit)

xtask/src/emit.rs Ctx::new (same_type validation) and the emit loop excluding explicit pairs; crates/ooxml-core/src/lens/move_subtree.rs check_unfiltered_for

The trait is read in opposite directions. detach_as and detach_same_part_as require Target: SameType<Source>, while the move APIs require Source: SameType<Target>. With the current rule this is safe: ParaRPr and RPr have different SDK complex types, so no automatic ParaRPr: SameType<RPr> impl exists. A ParaRPr→RPr move therefore does not compile, and the reverse move (RPr source into a ParaRPr slot) compiles but is refused at runtime by RequiredSkipMissing. The generator does not forbid an explicit rule between two entries that share a complex type, though. For such a rule A→B, the explicit pair is removed only from B's automatic partners. The automatic A: SameType<B> impl with an empty REQUIRED_SKIP would still be generated, and move_in::<B>(MoveSource<A>) would move A into B's slot with every child kept, bypassing the required skips. Suggested fix: reject explicit rules whose two entries share an SDK complex type, or also suppress the reverse automatic impl, and record the move direction in ADR-0002.

### n2 (nit)

crates/ooxml-core/tests/detach_required_skips.rs an_unfiltered_move_cannot_use_a_required_skip_pair

Only move_in is tested. check_move_in_by and move_in_by have the same new guard but no test, so a mutation that removes their check_unfiltered_for call would survive. Consider extending the test to all three entry points, with byte-identical output.

## Verification

- gh pr view 237: head 4c6f17b7, base eb43f3c9, one commit, 12 files. Read the full diff of codegen/allowlist/wml.toml, core error.rs, lens.rs, move_subtree.rs, same_part.rs and schema.rs, the new core test, xtask config.rs, emit.rs and main.rs, the ADR-0002 note, and the generated wml.rs additions.
- Filtered shape: retained() removes skips from slot names and sdk_names, drops empty slots (Empty when none are left), filters child_names and returns None for Unsupported content. The comparison uses the existing shape() string over attributes, attrs_incomplete, content and child_names. The unit test covers a match, a missing skip, slot order, limits, an attribute default and attrs_incomplete.
- Codegen: names come from the allowlist entries; the impl is emitted on the target ('to') with SameType<from>; cross-group pairs get a cfg; skip QNames are resolved through qname_expr, and an unknown prefix is an error. Generated: impl ooxml_core::SameType<ParagraphMarkRunProperties> for RunProperties with REQUIRED_SKIP.
- Runtime: check_required_skips runs first in detach_as and detach_same_part_as and returns NotDetachable(RequiredSkipMissing) with the first missing QName. All three public move entry points call check_unfiltered_for before plan_move or move_with_placement. Other SameType users (the pptx write.rs detach helper) go through detach_as. The docx revisions.rs hand-written snapshot impls keep the default empty list, which is their existing behaviour.
- Tests: every one of the 8 names missing refuses both detach modes with unchanged XML; a full skip list copies only w:b; an unfiltered move_in is refused with unchanged XML.
- CI on 4c6f17b7 at review time: XLSX package types SUCCESS; test/clippy/codegen, libreoffice, the pptx, docx and xlsx read-back jobs and both Python binding jobs IN_PROGRESS.
- Code reading only, no scratch compilation, as the task allows. The temporary pr/237 ref was deleted. No project files, comments, pushes or merges.
