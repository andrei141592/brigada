"""Read seven local calendar days. Only aggregates leave this process."""
from collections import Counter
from contextlib import closing
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import sqlite3

# Unicode letters and numbers, with internal apostrophes and hyphens.
WORD = re.compile(r"[^\W_]+(?:[-’'‑][^\W_]+)*")


def multiplier(path):
    try:
        value = json.loads(path.read_bytes())["multiplier"]
        if type(value) is int and 1 <= value <= 100:
            return value
    except (OSError, ValueError, TypeError, KeyError, RecursionError):
        pass
    return 3


def report(path, today):
    first = today - timedelta(days=6)
    start = datetime.combine(first, datetime.min.time()).astimezone(timezone.utc)
    totals = Counter()
    daily = Counter()
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        since = db.execute("SELECT since FROM settings WHERE id=1").fetchone()[0]
        since = datetime.fromisoformat(since).astimezone().date()
        for project, stamp, prompt in db.execute(
                "SELECT project, sent_at, prompt FROM prompts WHERE sent_at >= ?",
                (start.isoformat(timespec="microseconds"),)):
            day = datetime.fromisoformat(stamp).astimezone().date()
            if first <= day <= today:
                words = sum(1 for _ in WORD.finditer(prompt))
                totals[project, (today - day).days] += words
                daily[day] += words
    names = {}
    for project, _ in totals:
        names.setdefault(Path(project).name, set()).add(project)
    rows = []
    for (project, age), count in totals.items():
        name = Path(project).name
        if not name or len(names[name]) > 1:
            name = project
        rows.append(dict(name=name, age=age, words=count))
    days = [today - timedelta(days=i) for i in range(7)]
    return dict(rows=rows, partial=False,
                daily=[(day.strftime("%d/%m"), daily[day]) for day in days if day >= since])


if __name__ == "__main__":
    data = Path(os.getenv("XDG_DATA_HOME") or Path.home() / ".local/share")
    config = Path(os.getenv("XDG_CONFIG_HOME") or Path.home() / ".config")
    result = report(data / "brigada/prompts.sqlite3", datetime.now().date())
    result["multiplier"] = multiplier(config / "brigada/prompt-time.json")
    print(json.dumps(result))
