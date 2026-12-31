#!/usr/bin/env python3
"""One run of a lib test binary (called once per binary: ooxml-xlsx, ooxml-xlsx-oracles) with a mutant on; used by tools/mutation-parity.sh.

usage: mutation-parity-run.py <bin> <mutant> <pr 0|1> <timeout s> <threads> <workdir>
Prints "<killed 0|1|2> <seconds> <load>"; 2 = error (non-zero exit with no test failure line: abort, spawn failure). Killed = a test failed that did not skip itself
(mutant_env::own writes its name to OOXML_MUTANT_SKIPLOG first); the run stops at the first such
failure. A run that hangs past the timeout counts as killed. Runs under tools/heavy.sh."""
import os, signal, subprocess, sys, time

binp, mutant, pr, limit, threads, work = sys.argv[1:7]
skiplog = os.path.join(work, "skips.log")
open(skiplog, "w").close()
# as tools/mutation-parity-src.sh: a fixed PROPTEST_RNG_SEED, and the crate directory as the cwd (as `cargo test`
# does), so the committed proptest-regressions replay and the mutant draws the baseline's cases
env = dict(os.environ, OOXML_MUTANT=mutant, OOXML_MUTANT_SKIPLOG=skiplog, PROPTEST_RNG_SEED=os.environ.get("MP_PROPTEST_SEED", "1"))
crate = "crates/ooxml-xlsx-oracles" if os.path.basename(binp).startswith("ooxml_xlsx_oracles") else "crates/ooxml-xlsx"
# #739 step 7: the test code decides what PR mode is. OOXML_FULL_ORACLES unset = PR (1/4 case counts, the
# generator-stream tests skip themselves); =1 = FULL (default counts, nothing skips). Inherited limits are dropped.
for k in ("OOXML_J0_CASES", "OOXML_J1_CASES", "OOXML_J2_CASES", "OOXML_J2B_CASES", "OOXML_J3_CASES", "OOXML_J3C_CASES", "OOXML_FULL_ORACLES"):
    env.pop(k, None)
if pr != "1":
    env["OOXML_FULL_ORACLES"] = "1"
t0 = time.time()
p = subprocess.Popen([os.path.abspath("tools/heavy.sh"), os.path.abspath(binp), f"--test-threads={threads}"], cwd=crate, env=env, stdout=subprocess.PIPE,
                     stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True)
killed = 0
failed_any = False
deadline = None  # starts at the first "running N tests" line: heavy.sh's wait for the lock is not run time
import selectors
sel = selectors.DefaultSelector()
sel.register(p.stdout, selectors.EVENT_READ)
buf = ""
while not killed:
    if deadline is not None and time.time() > deadline:
        killed = 1
        break
    if not sel.select(1):
        if p.poll() is not None:
            break
        continue
    chunk = os.read(p.stdout.fileno(), 65536).decode(errors="replace")
    if not chunk:  # EOF: everything is read, including what came after the exit
        break
    buf += chunk
    *lines, buf = buf.split("\n")
    for l in lines:
        if deadline is None and l.startswith("running "):
            t0 = time.time()
            deadline = t0 + float(limit)
        if l.startswith("test ") and l.endswith(" ... FAILED"):
            failed_any = True
            name = l[5:-len(" ... FAILED")]
            skipped = set(open(skiplog).read().split("\n"))
            if name not in skipped:
                killed = 1
if killed:
    os.killpg(p.pid, signal.SIGKILL)
rc = p.wait()
if not killed and rc != 0 and not failed_any:
    killed = 2  # abnormal exit that is not a test failure: not a survivor
print(killed, int(time.time() - t0), open("/proc/loadavg").read().split()[0])
# a failing proptest case under a mutant is persisted into the tree: drop it, so it neither dirties the tree nor replays in the next run
subprocess.run(["git", "checkout", "-q", "--", "crates/ooxml-xlsx-oracles/proptest-regressions"], check=False)
subprocess.run(["git", "clean", "-fdq", "--", "crates/ooxml-xlsx/proptest-regressions", "crates/ooxml-xlsx-oracles/proptest-regressions", "proptest-regressions"], check=False)
