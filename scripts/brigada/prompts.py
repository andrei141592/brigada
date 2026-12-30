"""Private, opt-in SQLite archive for interactive Brigada agents on Linux."""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import runpy
import sqlite3
import sys
import time

HOME = Path.home()
ROOT = Path(os.getenv("BRIGADA_PROJECTS_DIR", HOME / "Projects"))
DB = Path(os.getenv("XDG_DATA_HOME", HOME / ".local/share")) / "brigada/prompts.sqlite3"


def project(cwd):
    path = Path(cwd)
    if path.is_relative_to(ROOT):
        parts = path.relative_to(ROOT).parts
        if parts:
            return str(ROOT / parts[0])
    return str(path)


def instant(value):
    stamp = datetime.fromisoformat(value)
    if stamp.tzinfo is None:
        raise ValueError("missing timezone")
    return stamp.astimezone(timezone.utc).isoformat(timespec="microseconds")


def initialize(db, since):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY CHECK(id=1), since TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS prompts (
            id INTEGER PRIMARY KEY, project TEXT NOT NULL, cwd TEXT NOT NULL,
            sent_at TEXT NOT NULL, agent TEXT NOT NULL, session_id TEXT NOT NULL,
            event_id TEXT NOT NULL, prompt TEXT NOT NULL,
            UNIQUE(agent, session_id, event_id));
        CREATE INDEX IF NOT EXISTS by_project ON prompts(project, sent_at);
        CREATE INDEX IF NOT EXISTS by_sent_at ON prompts(sent_at);
    """)
    with db:
        db.execute("INSERT OR IGNORE INTO settings VALUES(1, ?)", (instant(since),))
    return db.execute("SELECT since FROM settings").fetchone()[0]


def extract(agent, event, session, cwd, offset):
    if agent == "codex":
        if event.get("type") == "turn_context":
            return event["payload"]["cwd"]
        if event.get("type") != "event_msg":
            return
        payload = event["payload"]
        if payload["type"] == "item_completed":
            item = payload["item"]
            if item["type"] != "UserMessage":
                return
            content = item["content"]
            key = item.get("id")
        elif payload["type"] == "user_message":
            content = payload["message"]
            key = payload.get("id")
        else:
            return
    else:
        if (event.get("type") != "user" or event.get("sessionId") != session
                or any(event.get(k) for k in ("isMeta", "isSidechain", "isCompactSummary"))
                or (event.get("origin") or {}).get("kind", "human") != "human"
                or event.get("promptSource") == "system"):
            return
        content = event["message"]["content"]
        key = event["uuid"]
        cwd = event["cwd"]
    if isinstance(content, list):
        if any(b.get("type") == "tool_result" for b in content):
            return
        if not any(b.get("type") in ("text", "image", "local_image", "localImage", "document")
                   for b in content):
            return
        content = "\n".join(b["text"] for b in content if b.get("type") == "text")
    if isinstance(content, str) and Path(cwd).is_absolute():
        return (project(cwd), cwd, instant(event["timestamp"]), agent, session,
                key or f"offset:{offset}", content)


def read_log(db, source, since, previous):
    agent, path, session = source
    with path.open("rb") as stream:
        info = os.fstat(stream.fileno())
        identity = info.st_dev, info.st_ino
        if previous and previous[0] == identity and previous[1] <= info.st_size:
            _, offset, session, cwd = previous
            stream.seek(offset)
        else:
            cwd = ""
            if agent == "codex":
                line = stream.readline()
                if not line.endswith(b"\n"):
                    return
                header = json.loads(line)
                meta = header["payload"]
                if header["type"] != "session_meta" or meta.get("source") != "cli":
                    return
                session, cwd = meta["id"], meta["cwd"]
        while True:
            offset = stream.tell()
            line = stream.readline()
            if not line.endswith(b"\n"):
                return identity, offset, session, cwd
            if agent == "codex" and not any(token in line[:512] for token in
                    (b'"turn_context"', b'"UserMessage"', b'"user_message"')):
                continue
            try:
                row = extract(agent, json.loads(line), session, cwd, offset)
                if isinstance(row, str):
                    cwd = row
                elif row and row[2] >= since:
                    db.execute("""INSERT INTO prompts
                        (project,cwd,sent_at,agent,session_id,event_id,prompt)
                        VALUES(?,?,?,?,?,?,?) ON CONFLICT(agent,session_id,event_id) DO NOTHING""", row)
            except (ValueError, KeyError, TypeError, AttributeError, RecursionError):
                print("Invalid transcript record:", agent, offset, file=sys.stderr)


def sources(proc):
    for pid in proc.glob("[0-9]*"):
        try:
            agent = (pid / "comm").read_text().strip()
            if agent not in ("codex", "claude"):
                continue
            env = (pid / "environ").read_bytes().split(b"\0")
            if b"HOME=" + os.fsencode(HOME) not in env or b"HERDR_SESSION=brigada" not in env:
                continue
            if not any(
                    v.startswith(b"HERDR_PANE_ID=") and v[14:] for v in env):
                continue
            ticks = (pid / "stat").read_text().rsplit(") ", 1)[1].split()[19]
            started = datetime.fromtimestamp(
                time.time() - time.clock_gettime(time.CLOCK_BOOTTIME)
                + int(ticks) / os.sysconf("SC_CLK_TCK"), timezone.utc
            ).isoformat(timespec="microseconds")
            if agent == "codex":
                for fd in (pid / "fd").iterdir():
                    try:
                        path = fd.readlink()
                    except OSError:
                        continue
                    if path.is_absolute() and path.match("rollout-*.jsonl"):
                        yield (agent, path, None), started
            else:
                config = next((Path(os.fsdecode(v.split(b"=", 1)[1])) for v in env
                               if v.startswith(b"CLAUDE_CONFIG_DIR=")), HOME / ".claude")
                reg = json.loads((config / "sessions" / (pid.name + ".json")).read_bytes())
                session = reg["sessionId"]
                if (reg["pid"] == int(pid.name) and str(reg["procStart"]) == ticks
                        and reg["kind"] == "interactive" and re.fullmatch("[a-fA-F0-9-]{36}", session)):
                    directory = re.sub("[^a-zA-Z0-9]", "-", reg["cwd"])
                    yield (agent, config / "projects" / directory / (session + ".jsonl"), session), started
        except (OSError, ValueError, IndexError, TypeError, KeyError):
            continue


def poll(db, since, cache, proc=Path("/proc")):
    active = dict(sources(proc))
    updated = {}
    # Drain final writes once after the CLI exits.
    for source in active.keys() | cache.keys():
        try:
            with db:
                cutoff = max(since, active.get(source, since))
                state = read_log(db, source, cutoff, cache.get(source))
            if source in active and state:
                updated[source] = state
        except FileNotFoundError:
            continue
        except (OSError, ValueError, KeyError, TypeError):
            print("Cannot read transcript:", source[0], file=sys.stderr)
    return updated


def track_multiplier(db, path):
    read = runpy.run_path(str(Path(__file__).with_name("prompt-words.py")))["multiplier"]
    db.execute("""CREATE TABLE IF NOT EXISTS multiplier_history (
        changed_at TEXT PRIMARY KEY, multiplier INTEGER NOT NULL,
        words_per_minute INTEGER NOT NULL, source TEXT NOT NULL)""")
    previous = db.execute("""SELECT multiplier, words_per_minute FROM multiplier_history
                              ORDER BY changed_at DESC LIMIT 1""").fetchone()
    while True:
        current = read(path), 150
        if current != previous:
            with db:
                db.execute("INSERT INTO multiplier_history VALUES (?, ?, ?, 'observed')",
                           (datetime.now(timezone.utc).isoformat(timespec="microseconds"), *current))
            previous = current
        yield current


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["init", "watch", "status"])
    parser.add_argument("--since", help="initial ISO timestamp with UTC offset")
    args = parser.parse_args()
    os.umask(0o077)
    if args.action == "init":
        DB.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        DB.touch(mode=0o600, exist_ok=False)
    if DB.is_symlink() or not DB.is_file() or DB.stat().st_mode & 0o077:
        parser.error("initialize a private database first (0600)")
    db = sqlite3.connect(DB, timeout=15)
    if args.action == "init":
        initialize(db, args.since or datetime.now(timezone.utc).isoformat())
    since = db.execute("SELECT since FROM settings").fetchone()[0]
    if args.action != "watch":
        print(json.dumps(dict(database=str(DB), since=since, counts=dict(
            db.execute("SELECT agent,count(*) FROM prompts GROUP BY agent")))))
        return
    cache = {}
    config = Path(os.getenv("XDG_CONFIG_HOME") or HOME / ".config")
    history = track_multiplier(db, config / "brigada/prompt-time.json")
    while True:
        next(history)
        cache = poll(db, since, cache)
        time.sleep(1)


if __name__ == "__main__":
    main()
