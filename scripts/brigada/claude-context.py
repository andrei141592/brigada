"""Pass Claude status JSON through unchanged. Cache only the session's context percent."""
import json
import os
import re
import sys
import tempfile
from pathlib import Path


def publish(data, home):
    event = json.loads(data)
    session = event["session_id"]
    if not re.fullmatch(r"[a-fA-F0-9-]{36}", session):
        return
    context = event["context_window"]
    value = context.get("used_percentage")
    if value is None and context.get("current_usage") is None:
        value = 0
    if type(value) not in (int, float) or not 0 <= value <= 100:
        return
    folder = home / ".cache/brigada/claude-context"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=folder, delete=False) as out:
        out.write(str(int(value + 0.5)).encode())
    try:
        os.replace(out.name, folder / session)
    finally:
        Path(out.name).unlink(missing_ok=True)


if __name__ == "__main__":
    data = sys.stdin.buffer.read()
    sys.stdout.buffer.write(data)
    if os.environ.get("HERDR_SESSION") == "brigada":
        try:
            publish(data, Path.home())
        except (OSError, ValueError, TypeError, KeyError, AttributeError, RecursionError):
            pass
