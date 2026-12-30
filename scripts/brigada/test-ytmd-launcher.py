#!/usr/bin/env python3
"""The generated YTM Desktop launcher clears stale sockets and nothing else."""
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import unittest

SOURCE = (Path(__file__).resolve().parent/"install-ytmd.sh").read_text()
LAUNCHER = SOURCE.split("<<'LAUNCH'\n", 1)[1].split("\nLAUNCH\n", 1)[0] + "\n"
NAMES = ("ytmdesktop-ipc", "ytmdesktop-ipc.http")


class LauncherTest(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(root.cleanup)
        self.run_dir = Path(root.name)/"run"
        self.run_dir.mkdir(mode=0o700)
        app = Path(root.name)/".local/lib/youtube-music-desktop-app/youtube-music-desktop-app"
        app.parent.mkdir(parents=True)
        app.write_text('#!/bin/sh\necho "started $*"\n')
        app.chmod(0o755)
        self.launcher = Path(root.name)/"launcher"
        self.launcher.write_text(LAUNCHER)
        self.env = dict(os.environ, HOME=root.name, XDG_RUNTIME_DIR=str(self.run_dir))

    def start(self):
        result = subprocess.run(["bash", self.launcher, "--demo"], env=self.env,
                                capture_output=True, text=True, timeout=10)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertIn("started --password-store=gnome-libsecret --demo", result.stdout)

    def listen(self, name):
        server = socket.socket(socket.AF_UNIX)
        self.addCleanup(server.close)
        server.bind(str(self.run_dir/name))
        server.listen()
        return server

    def test_clean_start(self):
        self.start()

    def test_stale_sockets_are_removed(self):
        for name in NAMES:
            self.listen(name).close()
        self.listen("other-app").close()
        self.start()
        self.assertEqual([p.name for p in self.run_dir.iterdir()], ["other-app"])

    def test_live_sockets_are_kept(self):
        for name in NAMES:
            self.listen(name)
        self.start()
        self.assertEqual(len(list(self.run_dir.iterdir())), 2)

    def test_files_and_links_are_kept(self):
        (self.run_dir/NAMES[0]).write_text("mine")
        self.listen("other-app").close()
        (self.run_dir/NAMES[1]).symlink_to("other-app")
        self.start()
        self.assertEqual((self.run_dir/NAMES[0]).read_text(), "mine")
        self.assertTrue((self.run_dir/NAMES[1]).is_symlink())
        self.assertTrue((self.run_dir/"other-app").exists())


unittest.main()
