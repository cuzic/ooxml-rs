#!/usr/bin/env python3
"""One run of the lib test binary with a mutant on; used by tools/mutation-parity.sh.

usage: mutation-parity-run.py <bin> <mutant> <pr 0|1> <timeout s> <threads> <workdir>
Prints "<killed 0|1|2> <seconds> <load>"; 2 = error (non-zero exit with no test failure line: abort, spawn failure). Killed = a test failed that did not skip itself
(mutant_env::own writes its name to OOXML_MUTANT_SKIPLOG first); the run stops at the first such
failure. A run that hangs past the timeout counts as killed. Runs under tools/heavy.sh."""
import os, signal, subprocess, sys, time

binp, mutant, pr, limit, threads, work = sys.argv[1:7]
skiplog = os.path.join(work, "skips.log")
open(skiplog, "w").close()
env = dict(os.environ, OOXML_MUTANT=mutant, OOXML_MUTANT_SKIPLOG=skiplog)
# The case limits #739 step 7 sets in CI: PR = 1/4 of the defaults, FULL = the defaults, spelled out.
# Defaults (grep unwrap_or): J0 256, J1 256, J2 256, J2B 500, J3 256, J3C 256.
full = dict(OOXML_J0_CASES=256, OOXML_J1_CASES=256, OOXML_J2_CASES=256, OOXML_J2B_CASES=500, OOXML_J3_CASES=256, OOXML_J3C_CASES=256)
env.update({k: str(v // 4 if pr == "1" else v) for k, v in full.items()})
if pr == "1":
    # TODO(#739 step 7): nothing reads OOXML_PR_MODE yet, so the skipping of coverage/generator tests
    # is NOT modelled; set whatever step 7 reads here (and its FULL counterpart) when it lands.
    env["OOXML_PR_MODE"] = "1"
t0 = time.time()
p = subprocess.Popen(["tools/heavy.sh", binp, f"--test-threads={threads}"], env=env, stdout=subprocess.PIPE,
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
subprocess.run(["git", "checkout", "-q", "--", "crates/ooxml-xlsx/proptest-regressions"], check=False)
subprocess.run(["git", "clean", "-fdq", "--", "crates/ooxml-xlsx/proptest-regressions"], check=False)
