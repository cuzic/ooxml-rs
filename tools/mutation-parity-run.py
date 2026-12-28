#!/usr/bin/env python3
"""One run of the lib test binary with a mutant on; used by tools/mutation-parity.sh.

usage: mutation-parity-run.py <bin> <mutant> <pr 0|1> <timeout s> <threads> <workdir>
Prints "<killed 0|1> <seconds> <load>". Killed = a test failed that did not skip itself
(mutant_env::own writes its name to OOXML_MUTANT_SKIPLOG first); the run stops at the first such
failure. A run that hangs past the timeout counts as killed. Runs under tools/heavy.sh."""
import os, signal, subprocess, sys, time

binp, mutant, pr, limit, threads, work = sys.argv[1:7]
skiplog = os.path.join(work, "skips.log")
open(skiplog, "w").close()
env = dict(os.environ, OOXML_MUTANT=mutant, OOXML_MUTANT_SKIPLOG=skiplog)
if pr == "1":
    env["OOXML_PR_MODE"] = "1"
t0 = time.time()
p = subprocess.Popen(["tools/heavy.sh", binp, f"--test-threads={threads}"], env=env, stdout=subprocess.PIPE,
                     stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True)
killed = 0
deadline = None  # starts at the first "running N tests" line: heavy.sh's wait for the lock is not run time
import selectors
sel = selectors.DefaultSelector()
sel.register(p.stdout, selectors.EVENT_READ)
buf = ""
while p.poll() is None and not killed:
    if deadline is not None and time.time() > deadline:
        killed = 1
        break
    if not sel.select(1):
        continue
    chunk = os.read(p.stdout.fileno(), 65536).decode(errors="replace")
    buf += chunk
    *lines, buf = buf.split("\n")
    for l in lines:
        if deadline is None and l.startswith("running "):
            t0 = time.time()
            deadline = t0 + float(limit)
        if l.startswith("test ") and l.endswith(" ... FAILED"):
            name = l[5:-len(" ... FAILED")]
            skipped = set(open(skiplog).read().split("\n"))
            if name not in skipped:
                killed = 1
if killed:
    os.killpg(p.pid, signal.SIGKILL)
p.wait()
print(killed, int(time.time() - t0), open("/proc/loadavg").read().split()[0])
