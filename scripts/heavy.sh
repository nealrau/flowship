#!/bin/sh
# The build slot: at most two heavy builds at a time across every worktree on
# this Mac, so parallel builders do not exhaust memory. Use it for anything
# that compiles the app crate:
#   sh scripts/heavy.sh cargo test -p flowship --offline <filter>
# Light work (flowship-core, flowship-mcp, TypeScript) does not need it.
#
# It never waits or runs forever, so one hung test cannot block everyone:
#   exit 75   no slot came free within FLOWSHIP_HEAVY_WAIT seconds (default 200). Run it again.
#   exit 124  the command ran longer than FLOWSHIP_HEAVY_RUN seconds (default 380) and was
#             stopped with everything it started. A test that hangs is a bug: fix the test.
# Both limits together stay under the ten minutes a tool call may take.
#
# A command that already runs inside a slot may call this script again (for
# example scripts/check-windows.sh, which takes the slot itself, started
# through heavy.sh): the inner call runs at once inside the slot it has, so a
# nested call can never wait for itself.
exec /usr/bin/python3 - "$@" <<'PY'
import fcntl, os, signal, subprocess, sys, time

wait_limit = int(os.environ.get("FLOWSHIP_HEAVY_WAIT", "200"))
run_limit = int(os.environ.get("FLOWSHIP_HEAVY_RUN", "380"))
base = os.environ.get("FLOWSHIP_HEAVY_LOCK") or os.path.expanduser("~/Library/Caches/flowship-heavy")
# The first slot is the file the first version of this script locked, so both versions agree.
slots = [base + ".lock", base + "-2.lock"]
command = sys.argv[1:]
if not command:
    sys.exit("usage: sh scripts/heavy.sh <command> [arguments]")

# Already inside a slot (a parent heavy.sh holds it and set this for its command): run at once.
if os.environ.get("FLOWSHIP_HEAVY_HELD") == "1":
    os.execvp(command[0], command)

held = None
started = time.time()
while held is None:
    for path in slots:
        handle = open(path, "a")
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            held = handle
            break
        except OSError:
            handle.close()
    if held is None:
        if time.time() - started > wait_limit:
            sys.stderr.write("heavy.sh: both build slots stayed busy for %d s. Nothing ran. Run the command again.\n" % wait_limit)
            sys.exit(75)
        time.sleep(2)

# stdin is this script, so the command gets none. Its own session lets us stop every process it starts.
child = subprocess.Popen(command, stdin=subprocess.DEVNULL, start_new_session=True, env=dict(os.environ, FLOWSHIP_HEAVY_HELD="1"))

def stop(signum, frame):
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    sys.exit(128 + signum)

signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
signal.signal(signal.SIGHUP, stop)

try:
    code = child.wait(timeout=run_limit)
except subprocess.TimeoutExpired:
    try:
        os.killpg(child.pid, signal.SIGTERM)
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    sys.stderr.write("heavy.sh: stopped after %d s: the command did not finish (a test that hangs?). The build slot is free again.\n" % run_limit)
    sys.exit(124)
sys.exit(code if code >= 0 else 128 - code)
PY
