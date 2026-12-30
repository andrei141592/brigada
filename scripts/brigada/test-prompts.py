import json
from pathlib import Path
import runpy
import sqlite3
import tempfile
import unittest

archive = runpy.run_path(str(Path(__file__).with_name("prompts.py")))
ROOT = archive["ROOT"]
NOW = "2026-12-29T16:00:00Z"


class ArchiveTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "sample.jsonl"
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.since = archive["initialize"](self.db, NOW)

    def append(self, **record):
        with self.path.open("a") as out:
            print(json.dumps(record), file=out)

    def read(self, agent, state=None):
        with self.db:
            return archive["read_log"](self.db, (agent, self.path, "s"), self.since, state)

    def rows(self):
        return list(self.db.execute("SELECT project, prompt FROM prompts ORDER BY id"))

    def test_multiplier_history_survives_restart(self):
        for factor in (10, 10, 9):
            self.path.write_text(json.dumps({"multiplier": factor}))
            history = archive["track_multiplier"](self.db, self.path)
            next(history)
            next(history)
        self.path.unlink()
        next(history)
        self.assertEqual(list(self.db.execute(
            "SELECT multiplier, words_per_minute FROM multiplier_history ORDER BY rowid")),
            [(10, 150), (9, 150), (3, 150)])

    def test_codex(self):
        self.append(type="session_meta", payload=dict(source="cli", id="s", cwd=str(ROOT / "one/sub")))
        for key, stamp in enumerate(["2025-01-01T00:00:00Z", NOW, NOW]):
            item = dict(type="UserMessage", id=str(key), content=[dict(type="text", text="Țară\n'")])
            self.append(type="event_msg", timestamp=stamp, payload=dict(type="item_completed", item=item))
        self.append(type="turn_context", payload=dict(cwd=str(ROOT / "two")))
        self.append(type="response_item", payload=dict(role="user", content="ignore"))
        with self.path.open("a") as out:
            out.write('{"type":"event_msg",')
        state = self.read("codex")
        self.assertEqual(self.rows(), [(str(ROOT / "one"), "Țară\n'")] * 2)
        with self.path.open("a") as out:
            out.write('"timestamp":"' + NOW + '","payload":{"type":"user_message","message":"ok"}}\n')
        self.read("codex", state)
        self.read("codex")
        self.assertEqual(len(self.rows()), 3)
        self.assertEqual(self.rows()[-1], (str(ROOT / "two"), "ok"))

    def test_claude(self):
        for index, flags in enumerate([dict(isMeta=True), dict(isSidechain=True),
                dict(isCompactSummary=True), dict(origin=dict(kind="task-notification")),
                dict(promptSource="system"), dict()]):
            self.append(type="user", sessionId="s", timestamp=NOW, cwd="/outside",
                        uuid=str(index), message=dict(content="ok"), **flags)
        self.append(type="user", sessionId="s", timestamp=NOW, cwd="/outside",
                    uuid="result", message=dict(content=[dict(type="tool_result")]))
        self.append(type="user", sessionId="s", timestamp=NOW, cwd=str(ROOT / "two/sub"),
                    uuid="blocks", message=dict(content=[dict(type="image"), dict(type="text", text="a")]))
        self.read("claude")
        self.read("claude")
        self.assertEqual(self.rows(), [("/outside", "ok"), (str(ROOT / "two"), "a")])

    def test_not_brigada(self):
        pid = self.path.parent / "123"
        pid.mkdir()
        (pid / "comm").write_text("codex")
        (pid / "environ").write_bytes(b"HOME=" + bytes(Path.home()) + b"\0HERDR_PANE_ID=x\0")
        (pid / "stat").write_text("123 (codex) " + "1 " * 22)
        (pid / "fd").mkdir()
        (pid / "fd/1").symlink_to("/tmp/rollout-x.jsonl")
        self.assertEqual(list(archive["sources"](pid.parent)), [])
        with (pid / "environ").open("ab") as out:
            out.write(b"HERDR_SESSION=brigada\0")
        self.assertEqual(len(list(archive["sources"](pid.parent))), 1)


if __name__ == "__main__":
    unittest.main()
