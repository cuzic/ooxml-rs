# PR #630 review — round 2

- Reviewed head: `29e3d45b` (fixes for round 1 at `fac7cf5e`)
- Reviewer: Claude (Opus 5.5), reading the diff of `crates/ooxml-core/src/package/chunked.rs`, its tests and the ADR-0030 note
- **converged: yes** (Blocker 0 / Major 0 / Minor 0 / nit 0)

## Round 1 findings

| ID | Status | Check |
| --- | --- | --- |
| M1 | fixed | `deflate_on_workers` starts `workers - 1` threads with `Builder::spawn_scoped`, stops at the first `Err`, and the caller runs the same loop. The caller's `tx` is consumed by its own loop, so `rx` ends once every started worker is done; a failed spawn drops its clone. `the_caller_finishes_when_no_thread_starts` forces every spawn to fail at 2 and 8 workers and compares with the one-thread bytes; dropping the caller's loop or restoring the panic fails it (PR body). |
| m1 | fixed | `workers(len, chunks, cpus)` is unit-tested; HM2 and HM3 now fail. |
| m2 | fixed | The note says §3's "in one save" means per part, with the reason. |
| nits | fixed | 4 MiB explained as the interpolated 50 ms point rounded up; `available_parallelism` is asked only at or above the threshold (`cpus` is `FnOnce`); the ~52 ms gap is itemised from the code. |

Nothing new found. CI is read before the merge.
