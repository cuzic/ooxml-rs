# PR #237 review round 2

対象: core/same-type-required-skips @ 4984f25f7f7be5117f90515556d4b4e9b5ab1ee0
converged: yes

Validated read-only Claude Opus review via Herdr CoCla, job `40e0d4ad-b3ee-4350-b682-8b8658423722`.

PR #237 head is 4984f25f, matching the remote; 4c6f17b7..4984f25f is 580ff72a (round-1 review record) plus 4984f25f (n1, n2). Both round-1 nits are closed and I found no remaining defects. n1: the generator's new automatic_pair_overridden(n, e, rules) suppresses the automatic impl e: SameType<n> when an explicit rule n→e exists, and also when a rule e→n with a non-empty skip list exists. For a rule A→B with skips, neither automatic B: SameType<A> nor A: SameType<B> is generated, so no unfiltered move can carry A into B's slot. ADR-0002 records the direction and the suppression. n2: the core test now checks check_move_in_by and move_in_by (with callbacks that panic if a move is planned) as well as move_in, and each returns RequiredSkipMissing. Generated code is unchanged in this commit, as expected, because the current rule's types share no automatic pair.

No open findings and no required pre-merge changes.
