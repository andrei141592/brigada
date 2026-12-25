"""Non-destructive checks for the Nexus build wrapper and reload request."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import dev


class BuildTests(unittest.TestCase):
    def setUp(self):
        env = patch.dict(os.environ, {"HOME": str(Path.home()), "PATH": "/usr/bin"}, clear=True)
        env.start()
        self.addCleanup(env.stop)

    def test_build_and_benchmark_share_release_settings(self):
        with patch.object(subprocess, "run") as run:
            for name in ("build", "bench-render-scale"):
                dev.recipe([name], dev.settings())
                self.assertEqual(run.call_args.args[0][-2:], ["just", name])
                env = run.call_args.kwargs["env"]
                self.assertEqual(env["CARGO_PROFILE_RELEASE_INCREMENTAL"], "true")
                self.assertEqual(env["CARGO_BUILD_JOBS"], "4")
                self.assertEqual(env["CARGO_TARGET_DIR"], str(dev.ROOT / "target"))

    def test_checks_do_not_inherit_the_live_session(self):
        os.environ.update(HERDR_CONFIG_PATH="live", HERDR_SOCKET_PATH="live", HERDR_PANE_ID="live")
        with patch.object(subprocess, "run") as run:
            dev.recipe(["test"], dev.settings())
            self.assertNotIn("live", run.call_args.kwargs["env"].values())
            self.assertEqual(os.environ["HERDR_CONFIG_PATH"], "live")

    def test_check_runs_original_recipe(self):
        with patch.object(subprocess, "run") as run:
            dev.recipe(["check"], dev.settings())
            self.assertEqual(run.call_args.args[0][-2:], ["just", "check"])
            self.assertTrue(run.call_args.kwargs["check"])
            self.assertNotIn("CARGO_PROFILE_RELEASE_INCREMENTAL", run.call_args.kwargs["env"])

    def test_overrides(self):
        os.environ.update(BRIGADA_BUILD_JOBS="2", BRIGADA_TEST_THREADS="1", BRIGADA_INCREMENTAL="0")
        with patch.object(subprocess, "run") as run:
            dev.recipe(["build"], dev.settings())
            env = run.call_args.kwargs["env"]
            self.assertEqual(env["CARGO_PROFILE_RELEASE_INCREMENTAL"], "false")
            self.assertEqual(env["CARGO_BUILD_JOBS"], "2")
            self.assertEqual(env["NEXTEST_TEST_THREADS"], "1")
        os.environ["BRIGADA_BUILD_JOBS"] = "0"
        self.assertRaises(ValueError, dev.settings)

    def test_failed_checks_stop_before_build(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(dev, "TARGET", Path(tmp)), \
             patch.object(os, "nice"), patch.object(subprocess, "run") as run:
            run.side_effect = [None, None, subprocess.CalledProcessError(1, "bench")]
            with self.assertRaises(subprocess.CalledProcessError):
                dev.main(["ui-check"])
            self.assertEqual([call.args[0][-1] for call in run.call_args_list],
                             ["client::shell", "ui-hot-path-architecture-test", "bench-render-scale"])

    def test_build_failure_never_detaches(self):
        os.environ["HERDR_SESSION"] = "brigada"
        import ui
        with patch.object(sys, "argv", ["ui.py", "reload-ui", "--build"]), \
             patch.object(ui.socket, "socket") as connect, patch.object(subprocess, "run") as run:
            run.side_effect = subprocess.CalledProcessError(1, "build")
            self.assertRaises(subprocess.CalledProcessError, ui.request)
            self.assertEqual(run.call_args.args[0][-2:],
                             [Path.home() / "Projects/brigada/scripts/brigada/dev.py", "build"])
            connect.assert_not_called()


if __name__ == "__main__":
    unittest.main()
