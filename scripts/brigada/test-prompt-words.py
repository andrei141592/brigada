"""Calendar, grouping and privacy checks without real prompts."""
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import runpy
import sqlite3
import tempfile
import time

base = Path(__file__).parent
module = runpy.run_path(str(base / "prompt-words.py"))
report = module["report"]
multiplier = module["multiplier"]
initialize = runpy.run_path(str(base / "prompts.py"))["initialize"]
os.environ["TZ"] = "Europe/Bucharest"
time.tzset()
today = datetime(2026, 3, 30).date()
with tempfile.TemporaryDirectory() as tmp:
    config = Path(tmp) / "prompt-time.json"
    assert multiplier(config) == 3
    for value, expected in [(1, 1), (2, 2), (3, 3), (0, 3), (True, 3), ("5", 3), (101, 3)]:
        config.write_text(json.dumps({"multiplier": value}))
        assert multiplier(config) == expected
    config.write_text("{")
    assert multiplier(config) == 3
    path = Path(tmp) / "words.sqlite3"
    try:
        report(path, today)
        raise AssertionError("missing archive opened")
    except sqlite3.OperationalError:
        assert not path.exists()
    db = sqlite3.connect(path)
    initialize(db, "2026-03-01T10:00:00Z")
    assert report(path, today)["rows"] == []
    with db:
        for index, (age, project, agent, prompt) in enumerate([
                (0, "/p/demo", "codex", "Într-un\nșir, ‘unu’ 👋 !!!"),
                (0, "/p/demo", "claude", "unu doi"),
                (1, "/p/test", "codex", "13 l’été"),
                (6, "/p/demo", "claude", "ultimul"),
                (7, "/p/old", "codex", "old"),
                (-1, "/p/future", "codex", "later")]):
            stamp = datetime.combine(today - timedelta(days=age), datetime.min.time())
            db.execute("INSERT INTO prompts VALUES(NULL,?,?,?,?,?,?,?)", (
                project, project, stamp.astimezone(timezone.utc).isoformat(timespec="microseconds"),
                agent, "session", index, prompt))
    db.close()
    before = path.read_bytes()
    result = report(path, today)
    assert path.read_bytes() == before
    assert "șir" not in json.dumps(result, ensure_ascii=False)
    assert {(r["name"], r["age"]): r["words"] for r in result["rows"]} == {
        ("demo", 0): 5, ("test", 1): 2, ("demo", 6): 1}
    assert [n for _, n in result["daily"]] == [5, 2, 0, 0, 0, 0, 1]
    assert report(path, datetime(2026, 3, 1).date())["daily"] == [("01/03", 0)]
print("Prompt words OK")
