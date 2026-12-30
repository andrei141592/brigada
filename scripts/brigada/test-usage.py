"""Isolated checks for combined projects and Codex activity."""
import json
from datetime import datetime, timezone
from pathlib import Path
import runpy
import tempfile

read = runpy.run_path(str(Path(__file__).with_name("codex-usage.py")))["read"]
now = datetime(2026, 12, 24, 0, 30).astimezone().timestamp()


def record(seconds, count):
    stamp = datetime.fromtimestamp(now - seconds, timezone.utc).isoformat()
    return json.dumps(dict(type="token_usage_record", timestamp=stamp,
                           payload=dict(response_id=str(seconds), usage=dict(total_tokens=count)))) + "\n"


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "sessions").mkdir()
    file = root / "sessions/rollout-synthetic.jsonl"
    recent = record(1, 7) + record(14399, 11)
    file.write_text(recent)
    assert read(root, root, now)["tokens_4h"] is None
    older = record(14400, 23)
    file.write_text(older + recent + recent)
    data = read(root, root, now)
    assert data["tokens_4h"] == 18
    assert sum(r["tokens"] for r in data["rows"]) == 41
    file.write_text(older)
    assert read(root, root, now)["tokens_4h"] == 0
    file.write_text(older + recent + '{"type":"token_usage_record",\n')
    assert read(root, root, now)["tokens_4h"] is None

    context = dict(type="turn_context", payload=dict(cwd=str(root / "demo")))
    file.write_text(json.dumps(context) + "\n" + older + recent)
    claude = root / "claude"
    folder = claude / "projects" / "demo"
    agents = folder / "session" / "subagents"
    agents.mkdir(parents=True)

    def assistant(key, age, cwd, output=4):
        stamp = datetime.fromtimestamp(now - age * 86400, timezone.utc).isoformat()
        usage = dict(input_tokens=1, cache_creation_input_tokens=2,
                     cache_read_input_tokens=3, output_tokens=output,
                     cache_creation=dict(ephemeral_5m_input_tokens=2))
        return json.dumps(dict(type="assistant", cwd=str(cwd), timestamp=stamp,
                               message=dict(id=key, usage=usage))) + "\n"

    demo = root / "demo" / "nested"
    today = assistant("one", 0, demo)
    session = folder / "session.jsonl"
    session.write_text(assistant("one", 0, demo, 1) + today * 2 +
                       assistant("old", 7, demo) + assistant("outside", 0, "/") +
                       assistant("unfinished", 0, demo).rstrip())
    (agents / "agent.jsonl").write_text(today + assistant("two", 6, root / "other"))
    data = read(root, root, now, claude)
    assert not data["partial"] and data["tokens_4h"] == 18
    assert {(r["name"], r["age"]): r["tokens"] for r in data["rows"]} == {
        ("demo", 0): 17, ("demo", 1): 34, ("other", 6): 10, (None, 0): 10}
    session.write_text('{"usage":\n')
    data = read(root, root, now, claude)
    assert data["partial"] and data["tokens_4h"] == 18
print("Combined projects and four-hour Codex usage OK")
