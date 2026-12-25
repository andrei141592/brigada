"""Brigada's private Linux media adapter. One JSON command or snapshot per line."""
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import time
from urllib.parse import urlsplit

if "Desktop" not in globals():  # Rust embeds ytmd.py before this file.
    from ytmd import Desktop, APP
    from music import MusicMenu

CONFIG = Path(os.getenv("XDG_CONFIG_HOME") or Path.home()/".config")/"brigada/player.json"
STATIONS = ("LoFi", "Meditative", "Synthwave")
AUDIO = {".mp3", ".ogg", ".opus", ".wav", ".m4a", ".aac", ".flac", ".alac"}


def clean(value):
    return " ".join("".join(c if c.isprintable() else " " for c in str(value)[:300]).split())


def token(*data):
    return hashlib.sha256(repr(data).encode()).hexdigest()[:20]


def library(name):
    path = Path(name).expanduser().resolve(strict=True)
    if path.is_dir():
        items = []
        for f in path.iterdir():
            if f.suffix.lower() in AUDIO and not f.is_symlink() and f.is_file():
                items.append(f)
                if len(items) > 5000:
                    raise ValueError("Director prea mare")
        return sorted(items, key=lambda x: x.name.casefold())
    if not path.is_file():
        return []
    if path.suffix.lower() in AUDIO:
        return [path]
    if path.suffix.lower() not in (".m3u", ".m3u8") or path.stat().st_size > 1048576:
        return []
    items = []
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "://" in line:
            continue
        f = (path.parent/line).resolve()
        if f.suffix.lower() in AUDIO and f.is_file():
            items.append(f)
            if len(items) > 5000:
                raise ValueError("Playlist prea mare")
    return items


def valid_station(url):
    if not isinstance(url, str):
        return False
    parsed = urlsplit(url)
    return parsed.scheme == "https" and bool(parsed.hostname) and not parsed.username


def queue_items(state):
    queue = state.get("player", {}).get("queue") or {}
    items = (queue.get("items") or []) + (queue.get("automixItems") or [])
    return {token(i, item["videoId"]): (i, clean(item.get("title") or "Fără titlu"),
                                       clean(item.get("author") or ""))
            for i, item in enumerate(items[:1000]) if item and item.get("videoId")}


def desktop_view(desktop):
    state = desktop.state
    if not desktop.stream:
        return dict(title="Deschide YouTube Music Desktop", setup="open")
    if not desktop.ready():
        return dict(title=desktop.status or "Conectează Brigada la YTM Desktop", setup="pair")
    player = state["player"]
    video = state.get("video") or {}
    controls = []
    view = dict(title=clean(video.get("title") or "Alege un playlist"),
                artist=clean(video.get("author") or ""), controls=controls,
                playing=player.get("trackState") in (1, 2),
                identity=token("YTM", video.get("id")), notice=desktop.status, list_revision=desktop.revision,
                playlists=[[k, clean(label)] for k, label in desktop.playlists],
                queue=[[k, f"{i+1}. {title} — {artist}"]
                       for k, (i, title, artist) in queue_items(state).items()])
    if video:
        controls.extend(("prev", "toggle", "stop", "next"))
        if player.get("volume") is not None:
            view["volume"] = max(0, min(100, int(player["volume"])))
            controls.extend(("down", "up"))
        duration = int(video.get("durationSeconds") or 0)
        if duration > 0 and not video.get("isLive") and player.get("videoProgress") is not None:
            view.update(duration=duration, position=max(0, int(player["videoProgress"])))
            controls.extend(("back", "forward"))
    return view


class PrivatePlayer:
    """No public socket, system mixer, external playlists or shared mpv instance."""
    def __init__(self):
        self.socket, child = socket.socketpair()
        with child:
            self.process = subprocess.Popen(
                ["/usr/bin/mpv", "--no-config", "--idle=yes", "--no-video", "--no-ytdl",
                 "--load-unsafe-playlists=no", "--autoload-files=no", "--no-terminal",
                 "--no-resume-playback", "--no-audio-display", "--volume=50",
                 f"--input-ipc-client=fd://{child.fileno()}"],
                pass_fds=(child.fileno(),), stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.socket.settimeout(1)
        self.reader = self.socket.makefile("rb")
        self.sequence = 0
        self.ended = None

    def call(self, *args):
        self.sequence += 1
        self.socket.sendall((json.dumps(dict(command=args, request_id=self.sequence))+"\n").encode())
        while True:
            line = self.reader.readline(1048576)
            if not line:
                raise EOFError()
            reply = json.loads(line)
            if reply.get("event") == "end-file":
                self.ended = reply.get("reason")
            if reply.get("request_id") == self.sequence:
                if reply.get("error") != "success" and args[0] != "get_property":
                    raise ValueError("Comandă mpv indisponibilă")
                return reply.get("data")

    def get(self, name):
        return self.call("get_property", name)

    def close(self):
        self.reader.close()
        self.socket.close()
        try:
            self.process.wait(timeout=1)
        except subprocess.TimeoutExpired:
            self.process.terminate()
            self.process.wait(timeout=1)


def selected_video(state):
    queue = state["player"].get("queue") or {}
    index = queue.get("selectedItemIndex")
    items = queue.get("items") or []
    video = state.get("video") or {}
    return (video.get("metadataFilled") and isinstance(index, int)
            and 0 <= index < len(items) and items[index]
            and items[index].get("videoId") == video.get("id"))


class Player:
    def __init__(self):
        self.desktop = Desktop()
        self.mpv = None
        self.items = []
        self.index = 0
        self.source = "YTM"
        self.notice = ""
        self.view = {}
        self.volume = 50
        self.stations = {}
        self.error_until = 0
        self.pending_play = None
        self.music = MusicMenu()
        self.selection = None

    def play_selection(self, tracks, index):
        # The list stays private. Send only the individual track being played.
        key = tracks[index][0]
        self.desktop.send("changeVideo", dict(videoId=key))
        self.pending_play = None
        self.selection = (tracks, index)
        self.start_deadline = time.monotonic() + 10
        self.asked_play = False
        self.near_end = False

    def follow_selection(self, view):
        tracks, index = self.selection
        state = self.desktop.state
        video = state.get("video") or {}
        same = video.get("id") == tracks[index][0]
        now = time.monotonic()
        if self.start_deadline:
            if same and view.get("playing"):
                self.start_deadline = 0
            elif now >= self.start_deadline:
                self.selection = None
                self.warn("Redarea nu a fost confirmată")
                return
            else:
                view["notice"] = "Se încarcă piesa…"
                if same and not self.asked_play and selected_video(state):
                    self.asked_play = True
                    self.desktop.send("play")
                return
        if not same:
            self.selection = None
            if self.near_end and video and index+1 < len(tracks):
                self.play_selection(tracks, index+1)
            return
        if len(tracks) == 1:
            self.selection = None
            return
        progress = state["player"].get("videoProgress") or 0
        duration = view.get("duration", 0)
        if self.near_end and not view.get("playing") and progress >= duration > 0:
            self.near_end = False
            if index+1 < len(tracks):
                self.play_selection(tracks, index+1)
            return
        self.near_end = bool(view.get("playing") and duration > 0 and progress >= duration - 2
                             and not state["player"].get("adPlaying"))

    def warn(self, message):
        self.notice = message
        self.error_until = time.monotonic()+5

    def check_overlap(self):
        if self.desktop.poll().get("player", {}).get("trackState") in (1, 2):
            raise ValueError("YTM Desktop redă deja · pune pauză")

    def read_stations(self):
        try:
            configured = json.loads(CONFIG.read_text()).get("stations", {})
            if isinstance(configured, dict):
                self.stations.update({s: url for s, url in configured.items()
                                      if s in STATIONS and valid_station(url)})
        except (OSError, ValueError, AttributeError):
            pass

    def stop_private(self):
        if self.mpv:
            old, self.mpv = self.mpv, None
            old.close()

    def refresh(self):
        if time.monotonic() > self.error_until:
            self.notice = ""
        self.desktop.poll()
        if self.source == "YTM":
            view = desktop_view(self.desktop)
            if self.selection and not view.get("setup"):
                self.follow_selection(view)
            elif view.get("setup"):
                self.selection = None
            if self.music.page:
                view["catalog"] = self.music.poll()
        else:
            view = self.private_view()
            view["identity"] = token(self.source, self.index, self.items[self.index])
        view.update(source=self.source, stations=list(self.stations))
        if self.pending_play:
            identity, deadline, loading = self.pending_play
            if view.get("identity") != identity or view.get("playing"):
                self.pending_play = None
            elif time.monotonic() >= deadline:
                self.pending_play = None
                self.warn("Verifică redarea în YTM Desktop · workspace 13")
            else:
                if loading and selected_video(self.desktop.state):
                    # Navigation can select a track without starting playback.
                    self.pending_play = None
                    self.desktop.send("play")
                    self.pending_play = (identity, deadline, False)
                view["notice"] = "Se încarcă piesa…"
        if self.notice:
            view["notice"] = self.notice
        self.view = view
        return view

    def private_view(self):
        name = self.items[self.index][0]
        if not self.mpv:
            return dict(title=name, controls=["toggle", "prev", "next"])
        m = self.mpv
        idle = m.get("idle-active")
        if idle and m.ended in ("error", "eof"):
            if m.ended == "eof" and self.source == "Local" and self.index+1 < len(self.items):
                self.load(self.index+1)
                return dict(title=self.items[self.index][0])
            self.stop_private()
            if m.ended == "error":
                self.warn("Sursă indisponibilă · reîncearcă")
            return dict(title=name, controls=["toggle", "prev", "next"])
        meta = m.get("metadata") or {}
        tags = {k.lower(): clean(v) for k, v in meta.items()}
        controls = ["toggle", "stop", "prev", "next"]
        view = dict(title=name, controls=controls, playing=not idle and not m.get("pause"))
        volume = m.get("volume")
        if volume is not None:
            view["volume"] = int(volume)
            controls.extend(("up", "down"))
        if self.source == "Radio":
            view["artist"] = tags.get("icy-title", "")
        else:
            view.update(title=tags.get("title") or name, artist=tags.get("artist", ""))
            duration, pos = m.get("duration"), m.get("time-pos")
            if duration and pos is not None:
                view.update(duration=int(duration), position=max(0, int(pos)))
                if m.get("seekable"):
                    controls.extend(("back", "forward"))
        return view

    def load(self, index):
        self.stop_private()
        self.index = index % len(self.items)
        self.mpv = PrivatePlayer()
        self.mpv.call("set_property", "volume", self.volume)
        self.mpv.call("loadfile", str(self.items[self.index][1]), "replace")

    def select(self, source, items, index=0):
        if self.source == "YTM" and source != "YTM" and self.desktop.ready():
            if self.desktop.poll().get("player", {}).get("trackState") in (1, 2):
                self.desktop.send("pause")
                for _ in range(12):
                    time.sleep(.1)
                    if self.desktop.poll().get("player", {}).get("trackState") == 0:
                        break
                else:
                    raise ValueError("Pauza nu a fost confirmată")
        self.stop_private()
        self.source, self.items, self.index = source, items, index

    def transport(self, action):
        d = self.desktop
        current = desktop_view(d) if d.poll() else {}
        if current.get("identity") != self.view["identity"] or action not in current.get("controls", []):
            raise ValueError("Piesa s-a schimbat")
        if self.selection and action in ("prev", "next"):
            tracks, index = self.selection
            return self.play_selection(tracks, (index + (1 if action == "next" else -1)) % len(tracks))
        if action in ("toggle", "stop"):
            if action == "stop" or self.view["playing"]:
                if action == "stop":
                    self.selection = None
                self.near_end = False
                d.send("pause")
            elif not current["playing"]:
                # Companion can restore a title before it has a playable selection.
                state = d.state
                video_id = state["video"].get("id")
                loading = (state["player"].get("trackState") == -1
                           and not current.get("position") and bool(video_id)
                           and not selected_video(state))
                if loading:
                    target = dict(videoId=video_id)
                    if state.get("playlistId"):
                        target["playlistId"] = state["playlistId"]
                    d.send("changeVideo", target)
                else:
                    d.send("play")
                self.pending_play = (current["identity"], time.monotonic()+8, loading)
            if action == "stop" and "position" in current:
                d.send("seekTo", 0)
        elif action in ("back", "forward"):
            pos = current["position"] + (10 if action == "forward" else -10)
            d.send("seekTo", min(current["duration"], max(0, pos)))
        else:
            d.send({"up":"volumeUp", "down":"volumeDown", "prev":"previous", "next":"next"}[action])

    def command(self, cmd):
        self.notice = ""
        action = cmd["action"]
        if action in ("toggle", "stop", "next", "prev", "queue", "playlist", "local", "radio"):
            self.pending_play = None
        d = self.desktop
        if action == "catalog_close":
            self.music.page = {}
            self.music.options = []
            return
        if action == "catalog" and self.source == "YTM":
            video = d.poll().get("video") or {}
            if cmd["value"] == "current" and cmd.get("identity") != token("YTM", video.get("id")):
                video = {}
            self.music.command(cmd, video, self.play_selection)
            return
        if action in ("local", "radio", "queue", "playlist"):
            self.selection = None
        if action == "desktop":
            self.select("YTM", [])
        elif action == "open":
            if self.source != "YTM":
                self.select("YTM", [])
            subprocess.Popen([str(APP)], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=True)
        elif action in ("pair", "lists") and self.source == "YTM":
            d.background(action)
        elif action in ("queue", "playlist") and self.source == "YTM":
            key = cmd["value"]
            items = queue_items(d.poll())
            if action == "queue" and key in items:
                d.send("playQueueIndex", items[key][0])
            elif action == "playlist" and key in dict(d.playlists):
                d.send("changeVideo", dict(playlistId=key, videoId=None))
            else:
                raise ValueError("Lista s-a schimbat")
        elif action == "local":
            try:
                items = [(clean(f.stem), f) for f in library(cmd["value"])]
            except (OSError, RuntimeError, UnicodeError):
                raise ValueError("Cale locală indisponibilă") from None
            if not items:
                raise ValueError("Nicio piesă locală validă")
            self.select("Local", items)
        elif action == "radio":
            self.read_stations()
            if cmd.get("url") and cmd["value"] in STATIONS:
                if not valid_station(cmd["url"]):
                    raise ValueError("Adresă HTTPS invalidă")
                self.stations[cmd["value"]] = cmd["url"]
            items = [(s, self.stations[s]) for s in STATIONS if s in self.stations]
            if cmd["value"] not in dict(items):
                raise ValueError("Configurează postul în brigada/player.json")
            self.select("Radio", items, list(dict(items)).index(cmd["value"]))
        elif action in self.view.get("controls", []) and cmd.get("identity") == self.view["identity"]:
            if self.source == "YTM":
                self.transport(action)
            elif action == "stop":
                self.stop_private()
            elif action in ("prev", "next"):
                if not self.view.get("playing"):
                    self.check_overlap()
                self.load(self.index + (1 if action == "next" else -1))
            elif action == "toggle" and not self.mpv:
                self.check_overlap()
                self.load(self.index)
            elif self.mpv:
                if action == "toggle":
                    if not self.view["playing"]:
                        self.check_overlap()
                    self.mpv.call("set_property", "pause", self.view["playing"])
                elif action in ("up", "down"):
                    volume = self.view["volume"] + (5 if action == "up" else -5)
                    self.volume = max(0, min(100, volume))
                    self.mpv.call("set_property", "volume", self.volume)
                elif action in ("back", "forward"):
                    self.mpv.call("seek", 10 if action == "forward" else -10, "relative")
        else:
            raise ValueError("Sursă schimbată · verifică selecția")


def main():
    player = Player()
    previous = None
    player.read_stations()
    pending = b""
    try:
        while True:
            try:
                view = player.refresh()
                if previous != view:
                    print(json.dumps(view), flush=True)
                    previous = view
                if b"\n" not in pending and select.select([sys.stdin], [], [], 1)[0]:
                    chunk = os.read(0, 65536)
                    if not chunk:
                        return
                    pending += chunk
                if b"\n" in pending:
                    line, pending = pending.split(b"\n", 1)
                    player.command(json.loads(line))
            except (ValueError, KeyError, TypeError, OSError, EOFError, AttributeError, OverflowError) as exc:
                if isinstance(exc, BrokenPipeError) and not player.mpv:
                    return
                if isinstance(exc, (EOFError, OSError)) and player.mpv:
                    player.stop_private()
                player.warn(str(exc) if type(exc) is ValueError else "Sursă indisponibilă")
                time.sleep(.15)
    finally:
        player.stop_private()
        player.desktop.disconnect()


if __name__ == "__main__":
    main()
