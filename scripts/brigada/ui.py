"""Nexus launcher. Only the terminal's own child can be detached for a UI reload."""
import argparse
import errno
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile

BINARY = Path(__file__).with_name("brigada")
SESSION = os.environ["HERDR_SESSION"]
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
API = CONFIG / "herdr" / "sessions" / SESSION / "herdr.sock"
# Linux abstract sockets disappear when the owning terminal closes.
ADDRESS = f"\0brigada-ui-{os.getuid()}-{hashlib.sha256(os.fsencode(API)).hexdigest()}"


def same_user(sock):
    credentials = sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
    return struct.unpack("3i", credentials)[1] == os.getuid()


def check_server(binary):
    def run(*args):
        return subprocess.check_output(
            [binary, *args], stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=5
        )

    run("config", "check")
    info = json.loads(run("status", "server", "--json"))
    if not (info.get("running") and info.get("compatible")
            and info.get("endpoint_compatible") and info.get("session") == SESSION
            and info.get("socket") == str(API)):
        raise ValueError("Server incompatibil sau indisponibil.")
    return API.stat().st_ino


def attach(child):
    child.terminate()  # The TUI catches SIGTERM and sends Detach.
    child.wait(timeout=5)
    return subprocess.Popen([BINARY, "client"])  # Never auto-start a server here.


def reload_ui(child, source):
    with tempfile.TemporaryDirectory(dir=BINARY.parent) as tmp:
        staged = Path(tmp) / "brigada"
        backup = Path(tmp) / "previous"
        if source:
            shutil.copyfile(source, staged)
            staged.chmod(0o755)
            os.link(BINARY, backup)
        inode = check_server(staged if source else BINARY)
        if child.poll() is not None or API.stat().st_ino != inode:
            raise ValueError("Clientul sau serverul s-a închis.")
        if source:
            staged.replace(BINARY)
        try:
            new = attach(child)
            try:
                new.wait(timeout=0.8)
            except subprocess.TimeoutExpired:
                return new, None
            raise ValueError("Noua interfață a ieșit la pornire.")
        except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
            if source:
                backup.replace(BINARY)
            if child.poll() is not None:
                child = subprocess.Popen([BINARY, "client"])
            return child, str(exc)


def supervise():
    with socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET) as listener:
        try:
            listener.bind(ADDRESS)
        except OSError as exc:
            if exc.errno != errno.EADDRINUSE:
                raise
            # Additional clients can still attach without owning reloads.
            os.execv(BINARY, [str(BINARY), "client"])
        listener.listen(3)
        child = subprocess.Popen([BINARY])
        # Keyboard interrupts belong to the foreground TUI, not the supervisor.
        signal.signal(signal.SIGINT, lambda *_: None)
        signal.signal(signal.SIGTERM, lambda *_: child.terminate())
        while True:
            with os.fdopen(os.pidfd_open(child.pid), "rb") as pidfd:
                ready, _, _ = select.select([pidfd, listener], [], [])
                if pidfd in ready:
                    return child.wait()
            conn, _ = listener.accept()
            with conn:
                if not same_user(conn):
                    continue
                conn.settimeout(2)
                error = None
                try:
                    msg = conn.recv(8192)
                    if msg.startswith(b"reload:"):
                        child, error = reload_ui(child, os.fsdecode(msg[7:]))
                    elif msg != b"status":
                        continue
                except (OSError, ValueError, subprocess.SubprocessError) as exc:
                    error = str(exc)
                try:
                    conn.send(json.dumps(dict(session=SESSION, client_pid=child.pid,
                                              error=error)).encode())
                except OSError:
                    pass  # A disconnected requester must not close the UI.


def request():
    parser = argparse.ArgumentParser(prog="brigada reload-ui")
    flags = parser.add_mutually_exclusive_group()
    flags.add_argument("--install", type=Path, metavar="BINARY")
    flags.add_argument("--status", action="store_true")
    flags.add_argument("--build", action="store_true",
                       help="Compilează forkul local pe Nexus înainte de reconectare.")
    args = parser.parse_args(sys.argv[2:])
    if args.build:
        location = BINARY.with_name("source.json")
        source = json.loads(location.read_text()) if location.is_file() else Path.home() / "Projects/brigada"
        repo = Path(os.environ.get("BRIGADA_SOURCE") or source)
        subprocess.run([sys.executable, "-I", repo / "scripts/brigada/dev.py", "build"],
                       cwd=repo, check=True, stdout=sys.stderr)
        args.install = repo / "target/release/herdr"
    if args.install and not args.install.is_file():
        parser.error("Binarul trebuie să fie un fișier obișnuit.")
    path = os.fsencode(args.install.resolve(strict=True)) if args.install else b""
    with socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET) as conn:
        conn.settimeout(30)
        conn.connect(ADDRESS)
        if not same_user(conn):
            raise PermissionError("Alt utilizator deține socketul.")
        conn.send(b"status" if args.status else b"reload:" + path)
        result = json.loads(conn.recv(8192))
        print(json.dumps(result, ensure_ascii=False))
        return int(bool(result["error"]))


if __name__ == "__main__":
    try:
        sys.exit(supervise() if len(sys.argv) == 1 else request())
    except ConnectionRefusedError:
        sys.exit("Interfața nu este conectată. Deschide brigada într-un terminal.")
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
