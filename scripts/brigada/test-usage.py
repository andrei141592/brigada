"""Isolated rolling-window checks for the embedded Codex report."""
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
print("Four-hour usage OK")
