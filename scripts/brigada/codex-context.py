"""Track context usage, compactions and pending questions in open CLI rollouts, never by project."""
from datetime import datetime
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


def message_time(event, previous):
    stamp = datetime.fromisoformat(event["timestamp"].replace("Z", "+00:00"))
    return max(previous, int(stamp.timestamp() * 1000))


def count(stream, previous):
    offset, total, pending, used, latest = previous
    if offset > os.fstat(stream.fileno()).st_size:
        offset, total, pending, used, latest = 0, 0, False, None, 0
    stream.seek(offset)
    while True:
        prefix = stream.readline(512)
        if not prefix:
            return offset, total, pending, used, latest
        sample = TOKEN_COUNT.match(prefix)
        delivery = b'"type":"event_msg"' in prefix and any(marker in prefix for marker in (
            b'"item":{"type":"UserMessage"', b'"item":{"type":"AgentMessage"',
            b'"payload":{"type":"user_message"', b'"payload":{"type":"agent_message"'))
        record = prefix
        part = prefix
        while not part.endswith(b"\n"):
            part = stream.readline(65536)
            if sample and len(record) < 65536:
                record += part
            if not part:
                return offset, total, pending, used, latest  # Writer has not finished this record yet.
        if delivery:
            # Only inspect the fixed envelope, even for very large prompts.
            stamp = re.match(rb'^\{"timestamp":"([^"]+)"', prefix)
            if stamp:
                try:
                    latest = message_time({"timestamp": stamp[1].decode()}, latest)
                except (ValueError, OverflowError, OSError):
                    pass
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
    return config / "projects" / project / (session + ".jsonl"), registration.get("startedAt", 0)


def claude_percent(home, session, started):
    try:
        with (home / ".cache/brigada/claude-context" / session).open("rb") as stream:
            if os.fstat(stream.fileno()).st_mtime_ns // 1_000_000 < started:
                return None  # Previous process resuming the same conversation.
            value = int(stream.read(4))
            return value if 0 <= value <= 100 else None
    except (OSError, ValueError, TypeError):
        return None


def claude_message(event):
    if event.get("type") not in ("assistant", "user") or any(
            event.get(k) for k in ("isMeta", "isSidechain", "isCompactSummary")):
        return False
    message = event.get("message", {})
    if message.get("model") == "<synthetic>":
        return False
    content = message.get("content")
    if isinstance(content, str):
        return bool(content.strip())
    return isinstance(content, list) and any(
        isinstance(block, dict) and (block.get("type") == "text" and block.get("text")
                                    or event["type"] == "user" and block.get("type") == "image")
        for block in content)


def count_claude(stream, previous):
    offset, total, _, _, latest = previous
    if offset > os.fstat(stream.fileno()).st_size:
        offset, total, latest = 0, 0, 0
    stream.seek(offset)
    while True:
        line = stream.readline(65536)
        if not line:
            return offset, total, False, None, latest
        candidate = any(marker in line for marker in (
            b'"compact_boundary"', b'"type":"assistant"', b'"type":"user"'))
        part = line
        while not part.endswith(b"\n"):
            part = stream.readline(65536)
            if not part:
                return offset, total, False, None, latest
            if candidate and len(line) < 16 * 1024 * 1024:
                line += part
        if candidate:
            try:
                event = json.loads(line)
                if event.get("type") == "system" and event.get("subtype") == "compact_boundary":
                    total += 1
                elif claude_message(event):
                    latest = message_time(event, latest)
            except (ValueError, AttributeError, RecursionError, KeyError, TypeError, OverflowError, OSError):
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
                home = home or Path.home()
                registration = claude_log(pid, env, home)
                if registration is None:
                    continue
                log, started = registration
                used = claude_percent(home, log.stem, started)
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
                        active[key] = read_count(stream, cache.get(key, (0, 0, False, 0 if not claude else None, 0)))
                except FileNotFoundError:
                    if not claude or used is None:
                        continue
                    # A new Claude conversation may not have a transcript yet.
                    key = ("claude", log.stem)
                    active[key] = (0, 0, False, None, 0)
                except OSError:
                    continue
                if claude:
                    active[key] = (*active[key][:3], used, active[key][4])
                if pane in counts and counts[pane] != key:
                    ambiguous.add(pane)
                counts[pane] = key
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
