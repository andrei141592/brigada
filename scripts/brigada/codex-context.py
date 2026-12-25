"""Track context usage, compactions and pending questions in open CLI rollouts, never by project."""
import json
import os
import re
import sys
import time
from pathlib import Path

# Only inspect the envelope. Messages can themselves contain serialized events.
COMPACTED = re.compile(rb'^\{(?:"(?:timestamp|ordinal)":(?:"[^"]*"|\d+),)*"type":"compacted",')


TOKEN_COUNT = re.compile(rb'^\{(?:"(?:timestamp|ordinal)":(?:"[^"]*"|\d+),)*"type":"event_msg","payload":\{"type":"token_count",')


def context_used(record, previous):
    try:
        info = json.loads(record)["payload"]["info"]
        if info is None:  # Rate-limit update without a new token sample.
            return previous
        total = info["last_token_usage"]["total_tokens"]
        window = info["model_context_window"]
        # Codex excludes its fixed prompt overhead from both sides of the ratio.
        baseline = 12_000
        if type(total) is not int or type(window) is not int or window <= baseline or total < 0:
            return None
        available = window - baseline
        used = min(available, max(0, total - baseline))
        return (100 * used + available // 2) // available
    except (ValueError, KeyError, TypeError, RecursionError):
        return previous


def count(stream, previous):
    offset, total, pending, used = previous
    if offset > os.fstat(stream.fileno()).st_size:
        offset, total, pending, used = 0, 0, False, None
    stream.seek(offset)
    while True:
        prefix = stream.readline(512)
        if not prefix:
            return offset, total, pending, used
        sample = TOKEN_COUNT.match(prefix)
        record = prefix
        part = prefix
        while not part.endswith(b"\n"):
            part = stream.readline(65536)
            if sample and len(record) < 65536:
                record += part
            if not part:
                return offset, total, pending, used  # Writer has not finished this record yet.
        if COMPACTED.match(prefix):
            total += 1
            used = None
        elif sample:
            used = context_used(record, used)
        # Only the envelope can start a question. Quoted tools in messages
        # and a successful asynchronous tool return are not user answers.
        if b'"type":"response_item","payload":{"type":"function_call",' in prefix and b'"name":"request_user_input_async"' in prefix:
            pending = True
        elif pending and (
            (b'"type":"message",' in prefix and b'"role":"user"' in prefix
             and b'<send_user_message_question_reply>' in prefix)
            or any(b'"type":"event_msg","payload":{"type":"' + event + b'"' in prefix
                   for event in (b'task_complete', b'turn_aborted', b'task_started'))
        ):
            pending = False
        offset = stream.tell()


def claude_log(pid, env, home):
    # Claude closes the transcript between writes. Verify its live registration
    # against the process start time before trusting a reused PID.
    config = next((Path(os.fsdecode(v.split(b"=", 1)[1])) for v in env
                   if v.startswith(b"CLAUDE_CONFIG_DIR=")), home / ".claude")
    registration = json.loads((config / "sessions" / (pid.name + ".json")).read_bytes())
    started = (pid / "stat").read_text().rsplit(") ", 1)[1].split()[19]
    session = registration["sessionId"]
    if (registration["pid"] != int(pid.name) or str(registration["procStart"]) != started
            or registration["kind"] != "interactive"
            or not re.fullmatch(r"[a-fA-F0-9-]{36}", session)):
        return None
    project = re.sub(r"[^a-zA-Z0-9]", "-", registration["cwd"])
    return config / "projects" / project / (session + ".jsonl")


def count_claude(stream, previous):
    offset, total, _, _ = previous
    if offset > os.fstat(stream.fileno()).st_size:
        offset, total = 0, 0
    stream.seek(offset)
    while True:
        line = stream.readline(65536)
        if not line:
            return offset, total, False, None
        part = line
        while not part.endswith(b"\n"):
            part = stream.readline(65536)
            if not part:
                return offset, total, False, None
        if b'"compact_boundary"' in line:
            try:
                event = json.loads(line)
                if event.get("type") == "system" and event.get("subtype") == "compact_boundary":
                    total += 1
            except (ValueError, AttributeError, RecursionError):
                pass
        offset = stream.tell()


def is_rollout(fd):
    try:
        return fd.readlink().match("rollout-*.jsonl")
    except OSError:
        return False


def sample(proc, socket, cache, home=None):
    active = {}
    counts = {}
    ambiguous = set()
    for pid in proc.glob("[0-9]*"):
        try:
            command = (pid / "comm").read_bytes()
            if command not in (b"codex\n", b"claude\n"):
                continue
            env = (pid / "environ").read_bytes().split(b"\0")
            if b"HERDR_SOCKET_PATH=" + os.fsencode(socket) not in env:
                continue
            pane = next((v[14:].decode() for v in env if v.startswith(b"HERDR_PANE_ID=")), None)
            if not pane:
                continue
            claude = command == b"claude\n"
            if claude:
                log = claude_log(pid, env, home or Path.home())
                if log is None:
                    continue
                files = (log,)
            else:
                files = (fd for fd in (pid / "fd").iterdir() if is_rollout(fd))
            for fd in files:
                try:
                    with fd.open("rb") as stream:
                        stat = os.fstat(stream.fileno())
                        key = stat.st_dev, stat.st_ino
                        if not claude and key not in cache:
                            header = stream.readline(2048)
                            if b'"type":"session_meta"' not in header or b'"source":"cli"' not in header:
                                continue
                        read_count = count_claude if claude else count
                        active[key] = read_count(stream, cache.get(key, (0, 0, False, 0 if not claude else None)))
                        if pane in counts and counts[pane] != key:
                            ambiguous.add(pane)
                        counts[pane] = key
                except OSError:
                    continue
        except (OSError, ValueError, KeyError, TypeError, IndexError):
            continue
    cache.clear()
    cache.update(active)
    return {p: active[k][1:] for p, k in counts.items() if p not in ambiguous}


if __name__ == "__main__":
    cache = {}
    while True:
        print(json.dumps(sample(Path("/proc"), sys.argv[1], cache)), flush=True)
        time.sleep(2)
