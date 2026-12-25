"""YTMDesktop 2.1 Companion v1. Only the private Nexus sockets are used."""
import http.client
import json
import os
from pathlib import Path
import select
import socket
import struct
import tempfile
import threading
import time
from contextlib import closing

APP = Path.home()/".local/bin/youtube-music-desktop-app"
KEY = Path(os.getenv("XDG_CONFIG_HOME") or Path.home()/".config")/"brigada/ytmd.token"


def endpoint():
    root = Path(os.environ["XDG_RUNTIME_DIR"])
    info = root.stat()
    if info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise OSError("runtime")
    return str(root/"ytmdesktop-ipc")


class LocalHTTP(http.client.HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(self.timeout)
        self.sock.connect(endpoint()+".http")


def request(route, data=None, timeout=1):
    headers = {"Content-Type": "application/json"}
    if not route.startswith("auth/"):
        headers["Authorization"] = KEY.read_text().strip()
    with closing(LocalHTTP("localhost", timeout=timeout)) as conn:
        conn.request("GET" if data is None else "POST", "/api/v1/"+route,
                     None if data is None else json.dumps(data), headers)
        res = conn.getresponse()
        if res.status in (401, 403):
            raise PermissionError()
        if res.status == 429:
            raise ValueError("Așteaptă puțin și reîncearcă")
        if res.status not in (200, 204):
            raise OSError()
        body = res.read(4*1024*1024)
        return json.loads(body) if body else None


def authorize(show):
    auth = dict(appId="brigada", appName="Brigada", appVersion="1.0.0")
    code = request("auth/requestcode", auth)["code"]
    if not isinstance(code, str) or len(code) != 4 or not code.isdigit():
        raise ValueError()
    show(code)
    secret = request("auth/request", dict(appId="brigada", code=code), 35)["token"]
    if not isinstance(secret, str) or not secret.isalnum():
        raise ValueError()
    KEY.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=KEY.parent, delete=False) as f:
        f.write(secret.encode())
        f.close()
        os.replace(f.name, KEY)


class Desktop:
    def __init__(self):
        self.stream = None
        self.state = {}
        self.rejected = False
        self.status = ""
        self.playlists = []
        self.expiry = 0
        self.job = None
        self.revision = 0

    def background(self, kind):
        if self.job and self.job.is_alive():
            return
        if kind == "lists" and time.monotonic() < self.expiry:
            self.revision += 1
            return

        def run():
            try:
                if kind == "pair":
                    authorize(lambda code: setattr(self, "status", "Verifică în YTM Desktop · "+code))
                    self.rejected = False
                else:
                    rows = request("playlists", timeout=35)
                    self.playlists = [(r["id"], r["title"]) for r in rows if r.get("id")]
                    self.expiry = time.monotonic()+60
                self.status = "Niciun playlist disponibil" if kind == "lists" and not self.playlists else ""
            except (OSError, KeyError, ValueError, TypeError, AttributeError, http.client.HTTPException) as exc:
                if kind == "pair":
                    self.status = "Settings → Integrations → Enable companion authorization · apoi clic aici"
                else:
                    self.rejected = isinstance(exc, PermissionError)
                    self.status = "Playlisturi indisponibile"
            finally:
                if kind == "lists":
                    self.revision += 1
        self.status = "Se conectează…" if kind == "pair" else "Se încarcă playlisturile…"
        self.job = threading.Thread(target=run, daemon=True)
        self.job.start()

    def disconnect(self):
        if self.stream:
            self.stream.close()
        self.stream = None
        self.state = {}
        self.playlists = []
        self.expiry = 0

    def poll(self):
        try:
            if not self.stream:
                self.stream = socket.socket(socket.AF_UNIX)
                self.stream.settimeout(.4)
                self.stream.connect(endpoint())
                self.stream.sendall(struct.pack("<ii2s", 1, 2, b"v1"))
                self.ping = time.monotonic()
                self.packet = bytearray()
            if time.monotonic()-self.ping > 12:
                self.stream.sendall(struct.pack("<i", 3))
                self.ping = time.monotonic()
            for _ in range(128):
                if not select.select([self.stream], [], [], 0)[0]:
                    break
                chunk = self.stream.recv(65536)
                if not chunk:
                    raise EOFError()
                self.packet.extend(chunk)
                self.parse()
        except (OSError, KeyError, EOFError, ValueError, TypeError):
            self.disconnect()
        return self.state

    def parse(self):
        buf = self.packet
        while len(buf) >= 4:
            op, = struct.unpack_from("<I", buf)
            if op == 4:
                del buf[:4]
                continue
            if op != 2:
                raise ValueError()
            if len(buf) < 12:
                return
            a, b = struct.unpack_from("<II", buf, 4)
            end = 12+a+b
            if end > 8*1024*1024:
                raise ValueError()
            if len(buf) < end:
                return
            if buf[12:12+a] == b"state-update":
                state = json.loads(buf[12+a:end])
                if not isinstance(state["player"], dict):
                    raise ValueError()
                self.state = state
            del buf[:end]

    def ready(self):
        return bool(self.state and not self.rejected and KEY.is_file())

    def send(self, command, data=None):
        if not self.ready():
            raise ValueError("Conectează YTM Desktop")
        payload = dict(command=command)
        if data is not None:
            payload["data"] = data
        try:
            request("command", payload)
        except PermissionError:
            self.rejected = True
            raise ValueError("Reconectează YTM Desktop") from None
        except (http.client.HTTPException, OSError):
            raise ValueError("YTM Desktop indisponibil") from None
