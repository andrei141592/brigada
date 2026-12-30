#!/usr/bin/python3 -I
"""Noninteractive Linux installation, diagnostics and validated TOML changes."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
if sys.version_info < (3, 11):
    sys.exit('{"ok":false,"error":"Brigada requires /usr/bin/python3 >= 3.11"}')
import tomllib
from urllib.parse import urlsplit

HOME = Path.home()
HERE = Path(__file__).resolve().parent
LIB = HOME / ".local/lib/brigada"
BIN = HOME / ".local/bin"
APP = BIN / "brigada"
PICKER = BIN / "brigada-project-shell"
CONFIG = Path(os.getenv("BRIGADA_CONFIG_PATH") or HOME / ".config/brigada/config.toml")
PLAYER = Path(os.getenv("XDG_CONFIG_HOME") or HOME / ".config") / "brigada/player.json"
STATE = Path(os.getenv("XDG_STATE_HOME") or HOME / ".local/state")
FILES = ("launcher", "ui.py", "manage.py", "fresh.py", "codex.bash", "claude.bash", "claude-context.py")
DEFAULTS = f'''onboarding = false

[terminal]
default_shell = {json.dumps(str(PICKER), ensure_ascii=False)}

[ui]
confirm_close = true
mouse_capture = true

[ui.sidebar.agents]
rows = [["state_icon", "machine", "tab"], ["agent"]]

[update]
version_check = false
'''.encode()


def required():
    return dict(linux=sys.platform == "linux", python311=sys.version_info >= (3, 11),
                pidfd=hasattr(os, "pidfd_open"), bash=os.access("/bin/bash", os.X_OK))


def check(binary, path):
    env = {k: v for k, v in os.environ.items() if not k.startswith("HERDR_")}
    env.update(HERDR_CONFIG_PATH=str(path.absolute()), HERDR_SESSION="brigada")
    result = subprocess.run([binary, "config", "check"], env=env, timeout=10,
                            stdin=subprocess.DEVNULL, capture_output=True)
    if result.returncode or result.stdout.strip() != b"config: ok":
        raise ValueError("config check rejected the candidate")


def doctor(build):
    tests = required()
    if build:
        for tool in ("cargo", "rustc", "cc", "mise", "git"):
            tests[tool] = bool(shutil.which(tool) or
                               (tool in ("cargo", "rustc") and os.access(HOME / ".cargo/bin" / tool, os.X_OK)))
    else:
        tests.update(launcher=os.access(APP, os.X_OK) and APP.resolve() == LIB / "launcher",
                     helpers=all((LIB / name).is_file() for name in FILES),
                     binary=os.access(LIB / "brigada", os.X_OK),
                     picker=os.access(PICKER, os.X_OK), config=False)
        if tests["binary"] and CONFIG.is_file():
            try:
                check(LIB / "brigada", CONFIG)
                tests["config"] = True
            except (OSError, ValueError, subprocess.SubprocessError):
                pass
    voice = Path(os.getenv("BRIGADA_VOXCLI_DIR") or HOME / "Projects/voxcli")
    optional = {name: bool(shutil.which(name)) for name in
                ("codex", "claude", "mpv", "wpctl", "omarchy-shell", "tmux", "sway", "wl-copy", "magick")}
    optional.update(voxcli=(voice / "mic_route.py").is_file(),
                    quota=(STATE / "omarchy/agents/usage").is_dir(),
                    youtube_desktop=(BIN / "youtube-music-desktop-app").is_file(),
                    search=(LIB / "search/bin/python").is_file(),
                    player_plugin=(LIB / "player-plugin.py").is_file())
    return dict(ok=all(tests.values()), required=tests, optional=optional,
                missing=[name for name, ok in tests.items() if not ok],
                config=str(CONFIG), command=str(APP), on_path=shutil.which("brigada") == str(APP))


def write_new(path, data, mode=0o600):
    # Publish only complete files and never follow or replace an existing destination.
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        staged = Path(tmp) / "new"
        staged.write_bytes(data)
        staged.chmod(mode)
        os.link(staged, path)


def install(binary):
    if not all(required().values()):
        raise ValueError("unsupported runtime")
    if HERE == LIB:
        raise ValueError("install from the checkout")
    sources = {LIB / name: HERE / name for name in FILES}
    sources.update({PICKER: HERE / PICKER.name, LIB / "brigada": binary})
    location = LIB / "source.json"
    targets = [*sources, APP, location, CONFIG]
    if len(set(targets)) != len(targets) or not CONFIG.is_absolute():
        raise ValueError("invalid or overlapping config path")
    for path in targets:
        if path.is_symlink() or path.exists():
            raise ValueError(f"destination exists, preserved {path}")
    if binary is None:
        report = doctor(True)
        if not report["ok"]:
            return report
        subprocess.run([sys.executable, "-I", HERE / "dev.py", "build"],
                       check=True, stdout=sys.stderr, stdin=subprocess.DEVNULL)
        binary = HERE.parents[1] / "target/release/herdr"
        sources[LIB / "brigada"] = binary
    with tempfile.TemporaryDirectory() as tmp:
        candidate = Path(tmp) / "config.toml"
        candidate.write_bytes(DEFAULTS)
        check(binary.resolve(strict=True), candidate)
    created = []
    try:
        for dst, src in sources.items():
            write_new(dst, src.read_bytes(), 0o755 if dst.name in ("brigada", "launcher", PICKER.name) else 0o644)
            created.append(dst)
        write_new(location, json.dumps(str(HERE.parents[1])).encode())
        created.append(location)
        write_new(CONFIG, DEFAULTS)
        created.append(CONFIG)
        APP.symlink_to("../lib/brigada/launcher")
        created.append(APP)
        report = doctor(False)
        if not report["ok"]:
            raise ValueError("installed runtime check failed")
        return report
    except BaseException:
        for path in reversed(created):
            path.unlink(missing_ok=True)
        raise


def stations(data):
    doc = json.loads(data)
    if not isinstance(doc, dict) or set(doc) != {"stations"} or not isinstance(doc["stations"], dict):
        raise ValueError("expected a stations object")
    for key, value in doc["stations"].items():
        if key not in ("LoFi", "Meditative", "Synthwave") or not isinstance(value, str):
            raise ValueError("invalid station")
        url = urlsplit(value)
        if url.scheme != "https" or not url.hostname or url.username is not None:
            raise ValueError("expected HTTPS station without credentials")
    return sorted(doc["stations"])


def configure(action, file, player):
    path = PLAYER if player else CONFIG
    if action == "defaults":
        return dict(ok=True, stations={}) if player else dict(ok=True, toml=DEFAULTS.decode())
    if not path.is_absolute() or path.is_symlink():
        raise ValueError("expected an absolute, regular config file")
    if player and not path.exists():
        if action in ("apply", "restore"):
            data = file.read_bytes()
            stations(data)
            write_new(path, data)
            return dict(ok=True, changed=True, created=True)
        if action == "export":
            write_new(file, b'{"stations":{}}')
            return dict(ok=True, file=str(file))
        return dict(ok=True, path=str(path), stations=[])
    if not path.is_file():
        raise ValueError("expected an absolute, regular config file")
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), "rb") as current:
        fcntl.flock(current, fcntl.LOCK_EX)
        data = current.read()
        if action == "show":
            if player:
                return dict(ok=True, path=str(path), stations=stations(data))
            settings = tomllib.loads(data.decode())
            ui = settings.get("ui", {})
            if not isinstance(ui, dict):
                raise ValueError("invalid ui section")
            return dict(ok=True, path=str(path), sections=sorted(settings),
                        ui={k: ui[k] for k in ("confirm_close", "mouse_capture") if type(ui.get(k)) is bool})
        if action == "export":
            write_new(file, data)
            return dict(ok=True, file=str(file))
        candidate = file.read_bytes()
        if player:
            stations(candidate)
        else:
            tomllib.loads(candidate.decode())
        with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
            staged = Path(tmp) / "config.toml"
            staged.write_bytes(candidate)
            staged.chmod(0o600)
            if not player:
                check(LIB / "brigada", staged)
            if not os.path.samestat(os.fstat(current.fileno()), path.lstat()) or path.read_bytes() != data:
                raise ValueError("configuration changed concurrently, retry")
            if candidate == data:
                return dict(ok=True, changed=False)
            with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".brigada-", suffix=path.suffix,
                                             delete=False) as backup:
                backup.write(data)
            staged.replace(path)
            return dict(ok=True, changed=True, backup=backup.name)


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(required=True, dest="command")
    commands.add_parser("doctor").add_argument("--build", action="store_true")
    commands.add_parser("install").add_argument("--binary", type=Path)
    actions = commands.add_parser("config").add_subparsers(required=True, dest="action")
    for name in ("defaults", "show", "export", "apply", "restore"):
        action = actions.add_parser(name)
        action.add_argument("--player", action="store_true")
        if name not in ("defaults", "show"):
            action.add_argument("file", type=Path)
    args = parser.parse_args()
    if args.command == "doctor":
        return doctor(args.build)
    if args.command == "install":
        return install(args.binary)
    return configure(args.action, getattr(args, "file", None), args.player)


if __name__ == "__main__":
    try:
        report = main()
    except (tomllib.TOMLDecodeError, json.JSONDecodeError, UnicodeError):
        report = dict(ok=False, error="invalid configuration syntax or encoding")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report = dict(ok=False, error=str(error))
    print(json.dumps(report))
    sys.exit(0 if report["ok"] else 1)
