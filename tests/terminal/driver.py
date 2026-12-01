"""Runs a program at a pseudo terminal and plays a list of steps on it.

Used by tests/terminal.rs. It reads one JSON object from stdin:
  {"args": [...], "env": {...}, "columns": 80, "steps": [...]}
and prints one JSON object with what happened. A step is one of:
  {"expect": "text"}   wait until the output (without escape sequences) has the text
  {"send": "text"}     type the text
  {"signal": "TERM"}   send a signal to the program
  {"wait": 0.3}        wait some seconds, and read what the program prints
  {"idle": 2}          wait some seconds without reading, so the output of the program backs up
  {"record": "name"}   note the state now: is the program stopped, is the terminal in line mode
  {"hangup": true}     close the terminal. With "detached": true in the object, the program has
                       no controlling terminal, so it gets no hangup signal (as under nohup
                       or docker exec); the result then has the CPU seconds it used after that
"""
import fcntl, json, os, pty, re, select, signal, struct, subprocess, sys, termios, time

spec = json.load(sys.stdin)
if spec.get("detached"):
    # A session of its own, without a controlling terminal.
    fd, slave = pty.openpty()
    child = subprocess.Popen(
        spec["args"], env=spec["env"], stdin=slave, stdout=slave, stderr=slave, start_new_session=True
    )
    os.close(slave)
    pid = child.pid
else:
    pid, fd = pty.fork()
    if pid == 0:
        os.environ.clear()
        os.environ.update(spec["env"])
        os.execv(spec["args"][0], spec["args"])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 24, spec.get("columns", 80), 0, 0))

raw = b""
ESCAPES = re.compile(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b[=>]")


def cpu_seconds():
    """The CPU time that the program used so far."""
    out = subprocess.run(["ps", "-o", "time=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    parts = [float(part) for part in out.replace("-", ":").split(":")] if out else [0.0]
    return sum(part * 60**power for power, part in enumerate(reversed(parts)))


def text():
    return ESCAPES.sub("", raw.decode("utf-8", "replace"))


def read(seconds):
    """Reads what the program printed, for at most `seconds`. False at the end of output."""
    global raw
    if fd is None:
        time.sleep(seconds)
        return False
    ready, _, _ = select.select([fd], [], [], seconds)
    if ready:
        try:
            data = os.read(fd, 65536)
        except OSError:
            return False
        if not data:
            return False
        raw += data
    return True


result = {"records": {}, "missing": None}
status = None
for step in spec["steps"]:
    if "expect" in step:
        end = time.time() + step.get("timeout", 10)
        seen = len(text()) if step.get("new") else 0
        while step["expect"] not in text()[seen:]:
            if time.time() > end or not read(0.1):
                result["missing"] = step["expect"]
                break
        if result["missing"]:
            break
    elif "send" in step:
        os.write(fd, step["send"].encode())
    elif "signal" in step:
        os.kill(pid, getattr(signal, "SIG" + step["signal"]))
    elif "wait" in step:
        end = time.time() + step["wait"]
        while time.time() < end:
            read(0.05)
    elif "idle" in step:
        time.sleep(step["idle"])
    elif "hangup" in step:
        before = cpu_seconds()
        os.close(fd)
        fd = None
        time.sleep(step.get("for", 3))
        result["cpu_after_hangup"] = cpu_seconds() - before
        done, state = os.waitpid(pid, os.WNOHANG)
        if done:
            status = state
    elif "record" in step:
        done, state = os.waitpid(pid, os.WUNTRACED | os.WNOHANG)
        if done and not os.WIFSTOPPED(state):
            status = state
        result["records"][step["record"]] = {
            "stopped": bool(done) and os.WIFSTOPPED(state),
            "line_mode": bool(termios.tcgetattr(fd)[3] & termios.ICANON),
            "cursor_shown": raw.rfind(b"\x1b[?25h") > raw.rfind(b"\x1b[?25l"),
        }

# The end: read the rest, and stop a program that does not end by itself.
end = time.time() + spec.get("end_timeout", 10)
while status is None and time.time() < end:
    read(0.05)
    done, state = os.waitpid(pid, os.WNOHANG)
    if done:
        status = state
result["ended"] = status is not None
if status is None:
    os.kill(pid, signal.SIGKILL)
    _, status = os.waitpid(pid, 0)
while fd is not None and read(0.05) and select.select([fd], [], [], 0)[0]:
    pass
result["exit"] = os.WEXITSTATUS(status) if os.WIFEXITED(status) else None
result["signal"] = os.WTERMSIG(status) if os.WIFSIGNALED(status) else None
result["line_mode"] = fd is None or bool(termios.tcgetattr(fd)[3] & termios.ICANON)
result["cursor_shown"] = raw.rfind(b"\x1b[?25h") >= raw.rfind(b"\x1b[?25l")
result["text"] = text()
result["raw"] = raw.decode("utf-8", "replace")
print(json.dumps(result))
