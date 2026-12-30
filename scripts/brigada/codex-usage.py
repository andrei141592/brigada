"""Read-only Codex and Claude project totals and four-hour Codex activity, in one pass.

Adapted from andrei.quota/projects.py. Keep the token and fork rules aligned.
MIT License

Copyright (c) 2026 Andrei (andrei141592)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""
import json
import os
import time
from collections import Counter
from datetime import date, datetime, timedelta
from pathlib import Path


try:
    from compression import zstd
    ZSTD_ERROR = zstd.ZstdError
except ImportError:
    zstd = None
    ZSTD_ERROR = ImportError


def project(cwd, root):
    if isinstance(cwd, str) and os.path.isabs(cwd):
        path = Path(os.path.normpath(cwd))
        if path.is_relative_to(root) and path != root:
            return path.relative_to(root).parts[0]
    return None


def count(usage):
    def number(key):
        value = usage.get(key)
        return value if type(value) is int and value > 0 else 0

    # Cached input and reasoning are already included in the two totals.
    return number("input_tokens") + number("output_tokens") or number("total_tokens")


def scan(lines, root, today, totals, seen, days, now, activity):
    cwd = thread = previous = None
    records = False
    partial = False
    name = None
    for line in lines:
        if not line.endswith(b"\n"):
            continue  # Codex may still be writing this event.
        # Codex puts the event type before the payload. Avoid searching large
        # tool outputs and decoding legacy mirrors of newer response records.
        head = line[:160]
        if b'"response_item"' in head or b'"event_msg"' in head:
            if records or b'"token_count"' not in line:
                continue
        elif not any(marker in line for marker in (
            b'"session_meta"', b'"turn_context"', b'"token_usage_record"', b'"token_count"'
        )):
            continue
        try:
            event = json.loads(line)
            if not isinstance(event, dict):
                continue
            kind = event.get("type")
            data = event.get("payload")
            if not isinstance(data, dict):
                continue
            if kind == "session_meta":
                if thread is None:
                    thread = str(data.get("id") or "")
                    cwd = data.get("cwd")
                    name = project(cwd, root)
                continue
            if kind == "turn_context":
                cwd = data.get("cwd") or cwd
                name = project(cwd, root)
                continue
            if kind == "token_usage_record":
                records = True
                if thread and data.get("thread_id", thread) != thread:
                    continue  # Inherited response in a fork.
                usage = data.get("usage")
                response = data.get("response_id")
                key = ("response", thread, str(response), json.dumps(
                    data.get("thread_token_usage"), sort_keys=True)) if response else None
            elif not records and data.get("type") == "token_count":
                info = data.get("info")
                if not isinstance(info, dict):
                    continue
                cumulative = info.get("total_token_usage")
                if cumulative and cumulative == previous:
                    continue
                previous = cumulative
                usage = info.get("last_token_usage")
                key = ("legacy", thread, json.dumps(cumulative, sort_keys=True)) if thread and cumulative else None
            else:
                continue
            tokens = count(usage) if isinstance(usage, dict) else 0
            if not tokens:
                continue
            stamp = datetime.fromisoformat(event["timestamp"].replace("Z", "+00:00")).astimezone()
            day = stamp.date()
            age = (today - day).days
            if not 0 <= age < days or (key and key in seen):
                continue
            if key:
                seen.add(key)
            totals[name, age] += tokens
            seconds = now - stamp.timestamp()
            if 0 <= seconds < 4 * 3600:
                activity["last_4h"] += tokens
            elif seconds >= 4 * 3600:
                activity["older"] = True
        except (ValueError, KeyError, TypeError, AttributeError, OverflowError, RecursionError, OSError):
            partial = True
    return partial


def add_claude(directory, root, today, midnight, days, totals):
    # One response can span several content blocks or appear in copied sessions.
    responses = {}
    partial = False
    for path in directory.rglob("*.jsonl"):
        try:
            if path.is_symlink() or not path.is_file() or path.stat().st_mtime < midnight:
                continue
            with path.open("rb") as stream:
                for line in stream:
                    if not line.endswith(b"\n") or b'"usage"' not in line:
                        continue
                    try:
                        event = json.loads(line)
                        if event.get("type") != "assistant":
                            continue
                        message = event["message"]
                        if message.get("model") == "<synthetic>":
                            continue
                        usage = message.get("usage")
                        if not isinstance(usage, dict):
                            continue
                        # Claude reports both cache categories separately from input.
                        tokens = sum(v for k in ("input_tokens", "output_tokens",
                                                 "cache_creation_input_tokens", "cache_read_input_tokens")
                                     if type(v := usage.get(k)) is int and v > 0)
                        if not tokens:
                            continue
                        stamp = datetime.fromisoformat(event["timestamp"].replace("Z", "+00:00"))
                        age = (today - stamp.astimezone().date()).days
                        if not 0 <= age < days:
                            continue
                        key = message.get("id") or event.get("requestId") or event.get("uuid")
                        if not isinstance(key, str) or not key:
                            partial = True
                            continue
                        if key not in responses or tokens > responses[key][0]:
                            responses[key] = (tokens, project(event.get("cwd"), root), age)
                    except (ValueError, KeyError, TypeError, AttributeError, OverflowError, RecursionError, OSError):
                        partial = True
        except OSError:
            partial = True
    for tokens, name, age in responses.values():
        totals[name, age] += tokens
    return partial


def read(codex, root, now, claude=None):
    today = datetime.fromtimestamp(now).date()
    days = 7
    activity = Counter()
    # A resumed session can have an old filename but a recent modification.
    midnight = datetime.combine(today - timedelta(days=days-1), datetime.min.time()).timestamp()
    totals = Counter()
    seen = set()
    partial = False
    for directory in (codex / "sessions", codex / "archived_sessions"):
        for path in directory.rglob("rollout-*.jsonl*"):
            if path.is_symlink() or not path.is_file():
                continue
            try:
                if path.stat().st_mtime < midnight:
                    continue
                if path.name.endswith(".jsonl.zst"):
                    if zstd is None:
                        partial = True
                        continue
                    stream = zstd.open(path, "rb")
                elif path.suffix == ".jsonl":
                    stream = path.open("rb")
                else:
                    continue
                with stream:
                    partial |= scan(stream, root, today, totals, seen, days, now, activity)
            except (OSError, EOFError, ZSTD_ERROR, ValueError):
                partial = True
    tokens_4h = activity["last_4h"] if activity["older"] and not partial else None
    if claude is not None:
        partial |= add_claude(claude / "projects", root, today, midnight, days, totals)
    rows = [{"name": name, "age": age, "tokens": tokens}
            for (name, age), tokens in totals.items()]
    return {"rows": rows, "partial": partial,
            "tokens_4h": tokens_4h}


if __name__ == "__main__":
    home = Path.home()
    print(json.dumps(read(Path(os.getenv("CODEX_HOME") or home / ".codex"),
                          Path(os.getenv("BRIGADA_PROJECTS_DIR") or home / "Projects"), time.time(),
                          Path(os.getenv("CLAUDE_CONFIG_DIR") or home / ".claude"))))
