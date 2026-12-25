"""Offline checks. No system media services, browser or audio device."""
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch
import wave

import player


import struct
import ytmd


class FakeDesktop:
    def __init__(self):
        self.sent = []
        self.stream = True
        self.status = ""
        self.revision = 0
        self.playlists = [("list", "Demo")]
        self.state = dict(video=dict(id="id", title="Example", author="Artist", durationSeconds=180),
                          player=dict(trackState=1, volume=50, videoProgress=12,
                                      queue=dict(items=[dict(videoId="one", title="First")],
                                                 automixItems=[dict(videoId="two", title="Second")])))
        self.ack = True

    def send(self, command, data=None):
        self.sent.append((command, data))
        if self.ack and command == "pause":
            self.state["player"]["trackState"] = 0

    def poll(self):
        return self.state

    def ready(self):
        return bool(self.state)


class Tests(unittest.TestCase):
    def setUp(self):
        self.p = player.Player()
        self.c = self.p.desktop = FakeDesktop()
        self.addCleanup(self.p.stop_private)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_single_click_commands_do_not_launch_browser(self):
        with patch.object(player.subprocess, "Popen") as launch:
            key = self.p.refresh()["identity"]
            for action in ("next", "prev", "forward", "back", "up", "down", "stop", "toggle"):
                self.p.command(dict(action=action, identity=key))
                self.p.refresh()
            launch.assert_not_called()
        self.assertEqual(self.c.sent, [("next", None), ("previous", None), ("seekTo", 22),
                                      ("seekTo", 2), ("volumeUp", None), ("volumeDown", None),
                                      ("pause", None), ("seekTo", 0), ("play", None)])

    def test_play_unloaded_track_then_resume(self):
        state = self.c.state
        state["playlistId"] = "list"
        state["video"]["metadataFilled"] = False
        state["player"].update(trackState=-1, videoProgress=0)
        state["player"]["queue"].update(items=[], selectedItemIndex=-1)
        cmd = dict(action="toggle", identity=self.p.refresh()["identity"])
        self.p.command(cmd)
        self.assertEqual(self.c.sent, [("changeVideo", dict(videoId="id", playlistId="list"))])
        self.assertIn("încarcă", self.p.refresh()["notice"])
        state["player"].update(trackState=1, videoProgress=12)
        self.assertFalse(self.p.refresh()["notice"])
        self.p.command(cmd)
        self.p.refresh()
        self.p.command(cmd)
        self.assertEqual(self.c.sent[1:], [("pause", None), ("play", None)])

    def test_play_once_after_selection_or_immediately_if_ready(self):
        state = self.c.state
        state["player"].update(trackState=-1, videoProgress=0)
        cmd = dict(action="toggle", identity=self.p.refresh()["identity"])
        self.p.command(cmd)
        state["video"]["metadataFilled"] = True
        queue = state["player"]["queue"]
        queue.update(selectedItemIndex=0)
        self.p.refresh()
        self.assertEqual(len(self.c.sent), 1)  # Previous queue item still selected.
        queue["items"][0]["videoId"] = "id"
        self.p.refresh()
        self.p.refresh()
        self.assertEqual(self.c.sent, [("changeVideo", {"videoId":"id"}), ("play", None)])
        self.p.command(cmd)
        self.assertEqual(self.c.sent[-1], ("play", None))
        self.assertEqual(len(self.c.sent), 3)

    def test_stop_cancels_delayed_play(self):
        state = self.c.state
        state["player"].update(trackState=-1, videoProgress=0)
        identity = self.p.refresh()["identity"]
        self.p.command(dict(action="toggle", identity=identity))
        self.p.command(dict(action="stop", identity=identity))
        state["video"]["metadataFilled"] = True
        state["player"]["queue"].update(selectedItemIndex=0, items=[dict(videoId="id")])
        self.p.refresh()
        self.assertNotIn(("play", None), self.c.sent)

    def test_unconfirmed_play_without_playlist(self):
        self.c.state["player"].update(trackState=-1, videoProgress=0)
        cmd = dict(action="toggle", identity=self.p.refresh()["identity"])
        with patch.object(player.time, "monotonic", return_value=10):
            self.p.command(cmd)
        self.assertEqual(self.c.sent, [("changeVideo", dict(videoId="id"))])
        with patch.object(player.time, "monotonic", return_value=20):
            self.assertIn("Verifică redarea", self.p.refresh()["notice"])
        self.assertEqual(len(self.c.sent), 1)

    def test_disconnected_recovery_and_stale_identity(self):
        key = self.p.refresh()["identity"]
        state = self.c.state
        self.c.stream, self.c.state = None, {}
        self.assertEqual(self.p.refresh()["setup"], "open")
        self.c.stream, self.c.state = True, state
        self.c.state["video"]["id"] = "new"
        self.p.refresh()
        with self.assertRaises(ValueError):
            self.p.command(dict(action="stop", identity=key))
        self.assertFalse(self.c.sent)

    def test_queue_and_playlists(self):
        view = self.p.refresh()
        key = view["queue"][1][0]
        self.p.command(dict(action="queue", value=key))
        self.p.command(dict(action="playlist", value=view["playlists"][0][0]))
        self.assertEqual(self.c.sent, [("playQueueIndex", 1),
                                       ("changeVideo", dict(playlistId="list", videoId=None))])
        self.c.state["player"]["queue"]["automixItems"].clear()
        with self.assertRaises(ValueError):
            self.p.command(dict(action="queue", value=key))

    def test_missing_metadata(self):
        self.c.state["video"] = None
        self.assertFalse(self.p.refresh()["controls"])
        self.assertFalse(self.c.sent)

    def test_pause_must_be_confirmed(self):
        self.c.ack = False
        with patch.object(player.time,"sleep"), self.assertRaises(ValueError):
            self.p.select("Local", [("fixture","path")])
        self.assertEqual(self.p.source,"YTM")
        self.assertIsNone(self.p.mpv)

    def test_overlap(self):
        self.p.select("Radio", [("LoFi", "test")])
        self.assertEqual(self.c.sent, [("pause", None)])
        self.c.state["player"]["trackState"] = 1
        with patch.object(player, "PrivatePlayer") as proc, self.assertRaises(ValueError):
            self.p.command(dict(action="toggle", identity=self.p.refresh()["identity"]))
        proc.assert_not_called()

    def test_fragments_and_pong(self):
        desktop = ytmd.Desktop()
        desktop.packet = bytearray()
        body = b'{"player":{"trackState":0}}'
        for byte in struct.pack("<IIII", 4, 2, 12, len(body))+b"state-update"+body:
            desktop.packet.append(byte)
            desktop.parse()
        self.assertEqual(desktop.state["player"]["trackState"], 0)

    def test_auth_private_and_revocation(self):
        desktop = ytmd.Desktop()
        desktop.state = self.c.state
        with patch.object(ytmd, "KEY", self.root/"key"), patch.object(ytmd, "request") as req:
            req.side_effect = [{"code":"1234"}, {"token":"fixture"}, PermissionError()]
            shown = []
            ytmd.authorize(shown.append)
            self.assertEqual(shown, ["1234"])
            self.assertEqual(ytmd.KEY.stat().st_mode & 0o777, 0o600)
            with self.assertRaises(ValueError):
                desktop.send("next")
            self.assertFalse(desktop.ready())

    def test_lists_cache(self):
        desktop = ytmd.Desktop()
        with patch.object(ytmd, "request", return_value=[dict(id="abc", title="demo")]) as req:
            desktop.background("lists")
            desktop.job.join()
            desktop.background("lists")
            req.assert_called_once()
            self.assertEqual(desktop.revision, 2)
            self.assertEqual(desktop.playlists, [("abc", "demo")])

    def test_radio_slots_are_manual_and_do_not_connect_on_selection(self):
        self.c.state.clear()
        with patch.object(player, "CONFIG", self.root/"player.json"), \
             patch.object(player, "PrivatePlayer") as proc:
            for name in player.STATIONS:
                self.p.command(dict(action="radio",value=name,url="https://radio.invalid/"+name))
                view=self.p.refresh()
                self.assertEqual(view["source"],"Radio")
                self.assertEqual(view["title"],name)
                self.assertNotIn("duration",view)
                self.assertNotIn("forward",view["controls"])
            self.assertEqual(len(view["stations"]),3)
            proc.assert_not_called()

    def test_local_scope(self):
        (self.root/"sub").mkdir()
        (self.root/"sub/ignored.wav").touch()
        (self.root/"a.wav").touch()
        queue=self.root/"list.m3u8"
        queue.write_text("#EXTM3U\nhttps://invalid.invalid/a.wav\na.wav\n")
        self.assertEqual(player.library(queue),[self.root/"a.wav"])
        self.assertEqual(player.library(self.root),[self.root/"a.wav"])

    def test_private_ipc_null_device(self):
        # A silent, disposable container exercises time, seek and pause.
        path=self.root/"fixture.wav"
        with wave.open(str(path),"wb") as w:
            w.setparams((1,1,8000,0,"NONE",""))
            w.writeframes(bytes([128])*8000*30)
        self.c.state.clear()
        before=path.stat().st_mtime_ns
        popen=subprocess.Popen
        with patch.object(player.subprocess,"Popen",lambda args,**kw:popen(args+["--ao=null"],**kw)):
            self.p.command(dict(action="local",value=str(path)))
            key=self.p.refresh()["identity"]
            self.p.command(dict(action="toggle",identity=key))
            proc=self.p.mpv.process
            for _ in range(40):
                time.sleep(.05)
                if self.p.refresh().get("duration"): break
            self.assertEqual(self.p.view["duration"],30)
            for cmd in ("toggle","up","forward"):
                self.p.command(dict(action=cmd,identity=key))
                time.sleep(.1)
                self.p.refresh()
            self.assertEqual(self.p.view["volume"],55)
            self.assertFalse(self.p.view["playing"])
            self.assertGreaterEqual(self.p.view["position"],9)
            self.p.command(dict(action="stop", identity=key))
            stopped = self.p.refresh()
            self.assertEqual(stopped["identity"], key)
            self.assertNotIn("stop", stopped["controls"])
            self.assertIn("toggle", stopped["controls"])
            self.assertIsNotNone(proc.poll())
        self.assertEqual(path.stat().st_mtime_ns,before)


if __name__=="__main__":
    unittest.main()
