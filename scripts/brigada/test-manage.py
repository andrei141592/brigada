"""Install from a release build in a private HOME. Never attach a live client."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
INSTALL = [ROOT / "scripts/brigada/manage.py", "install", "--binary", ROOT / "target/release/herdr"]


class Setup(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name) / "new home"
        self.app = self.home / ".local/bin/brigada"
        self.config = self.home / ".config/brigada/config.toml"
        self.env = dict(HOME=str(self.home), PATH=f"{self.app.parent}:/usr/bin:/bin")

    def invoke(self, *args, ok=True):
        result = subprocess.run(args, env=self.env, cwd="/", capture_output=True, timeout=15)
        self.assertEqual(result.returncode, 0 if ok else 1, result.stderr)
        report = json.loads(result.stdout)
        self.assertIs(report["ok"], ok)
        return report

    def test_roundtrip(self):
        self.invoke(*INSTALL)
        self.assertTrue(self.invoke(self.app, "doctor")["on_path"])
        self.assertFalse(self.invoke(self.app, "doctor")["optional"]["voxcli"])
        self.assertEqual(self.invoke(self.app, "config", "defaults")["toml"], self.config.read_text())
        self.assertTrue(self.invoke(self.app, "config", "show")["ui"]["confirm_close"])
        original = self.config.read_bytes() + b"# preserve comments\n"
        self.config.write_bytes(original)
        candidate = self.home / "candidate.toml"
        self.invoke(self.app, "config", "export", candidate)
        self.assertEqual(candidate.stat().st_mode & 0o777, 0o600)
        self.invoke(self.app, "config", "export", candidate, ok=False)
        candidate.write_bytes(original.replace(b"mouse_capture = true", b"mouse_capture = false"))
        changed = self.invoke(self.app, "config", "apply", candidate)
        self.assertFalse(self.invoke(self.app, "config", "show")["ui"]["mouse_capture"])
        self.assertFalse(self.invoke(self.app, "config", "apply", candidate)["changed"])
        self.assertEqual(Path(changed["backup"]).stat().st_mode & 0o777, 0o600)
        self.invoke(self.app, "config", "restore", changed["backup"])
        for bad in (b"[", b'[ui]\nmouse_capture = "invalid"'):
            candidate.write_bytes(bad)
            self.invoke(self.app, "config", "apply", candidate, ok=False)
        self.invoke(*INSTALL, ok=False)
        self.assertEqual(self.config.read_bytes(), original)
        self.config.unlink()
        self.config.symlink_to(candidate)
        self.invoke(self.app, "config", "restore", changed["backup"], ok=False)
        self.assertEqual(candidate.read_bytes(), bad)

    def test_player(self):
        self.invoke(*INSTALL)
        candidate = self.home / "player.json"
        previous = self.home / "previous.json"
        self.invoke(self.app, "config", "export", previous, "--player")
        candidate.write_text('{"stations":{"LoFi":"http://example.invalid"}}')
        self.invoke(self.app, "config", "apply", candidate, "--player", ok=False)
        candidate.write_text('{"stations":{"LoFi":"https://example.invalid"}}')
        self.invoke(self.app, "config", "apply", candidate, "--player")
        summary = self.invoke(self.app, "config", "show", "--player")
        self.assertEqual(summary["stations"], ["LoFi"])
        self.assertNotIn("example.invalid", str(summary))
        self.invoke(self.app, "config", "restore", previous, "--player")
        self.assertEqual(self.invoke(self.app, "config", "show", "--player")["stations"], [])

    def test_conflict(self):
        self.app.parent.mkdir(parents=True)
        self.app.symlink_to("missing")
        self.invoke(*INSTALL, ok=False)
        self.assertTrue(self.app.is_symlink())
        self.assertFalse(self.config.exists())
        self.assertFalse((self.home / ".local/lib/brigada").exists())

    def test_missing_dependencies(self):
        self.env["PATH"] = "/missing"
        result = self.invoke(INSTALL[0], "doctor", "--build", ok=False)
        self.assertIn("mise", result["missing"])
        self.assertFalse(result["optional"]["codex"])
        self.assertNotIn("codex", result["missing"])


if __name__ == "__main__":
    unittest.main()
