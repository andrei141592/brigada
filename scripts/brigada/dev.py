#!/usr/bin/python3 -I
"""Run the original Herdr recipes with a shared local build budget on Nexus."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / "target"
TOOLS = ["zig@0.16.0", "just@1.60.0"]
UI_CHECKS = [
    ["test-one", "client::shell"],
    ["ui-hot-path-architecture-test"],
    ["bench-render-scale"],
    ["build"],
]


def settings():
    jobs = int(os.environ.get("BRIGADA_BUILD_JOBS", "4"))
    threads = int(os.environ.get("BRIGADA_TEST_THREADS", "2"))
    if not (1 <= jobs <= 64 and 1 <= threads <= 64):
        raise ValueError("BRIGADA_BUILD_JOBS and BRIGADA_TEST_THREADS must be 1..64")
    incremental = os.environ.get("BRIGADA_INCREMENTAL", "1")
    if incremental not in ("0", "1"):
        raise ValueError("BRIGADA_INCREMENTAL must be 0 or 1")
    return dict(jobs=jobs, test_threads=threads, incremental=incremental == "1",
                nice=10, target=str(TARGET))


def recipe(args, options):
    env = os.environ.copy()
    # Commands started from an agent must not inherit the live session's
    # sockets, pane identity, launcher binary or config into test fixtures.
    for key in ("HERDR_CONFIG_PATH", "HERDR_SOCKET_PATH", "HERDR_CLIENT_SOCKET_PATH",
                "HERDR_SESSION", "HERDR_PANE_ID", "HERDR_TAB_ID", "HERDR_WORKSPACE_ID",
                "HERDR_BIN_PATH", "HERDR_STARTUP_CWD", "HERDR_ENV"):
        env.pop(key, None)
    env.update(PATH=str(Path.home() / ".cargo/bin") + os.pathsep + env["PATH"],
               CARGO_TARGET_DIR=options["target"], CARGO_BUILD_JOBS=str(options["jobs"]),
               NEXTEST_TEST_THREADS=str(options["test_threads"]))
    tools = TOOLS.copy()
    if args[0] in ("test-one", "test", "check", "ci", "ci-tests"):
        tools.append("cargo-nextest@0.9.154")
    if args[0] in ("test", "check", "ci", "ci-tests", "maintenance-test",
                   "integration-assets-test", "docs-contract-test"):
        tools.append("bun@1.5.0")
    # Keep upstream release, smoke and CI profiles independent of local builds.
    if args in (["build"], ["bench-render-scale"]):
        env.pop("CARGO_INCREMENTAL", None)
        env["CARGO_PROFILE_RELEASE_INCREMENTAL"] = str(options["incremental"]).lower()
    subprocess.run(["mise", "exec", *tools, "--", "just", *args],
                   cwd=ROOT, env=env, check=True)


def main(args):
    options = settings()
    if args == ["status"]:
        print(json.dumps(options, sort_keys=True))
        return
    if not args or (args[0] == "ui-check" and len(args) != 1):
        raise ValueError("Usage: scripts/brigada/dev.py status | ui-check | RECIPE [ARGS...]")
    os.nice(options["nice"])
    TARGET.mkdir(exist_ok=True)
    # Serialize debug tests and release builds too. Cargo uses separate locks.
    with (TARGET / ".brigada-build.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("Aștept verificarea sau compilarea Brigada deja pornită.", file=sys.stderr)
            fcntl.flock(lock, fcntl.LOCK_EX)
        if args == ["ui-check"]:
            for step in UI_CHECKS:
                recipe(step, options)
            scripts = ROOT / "scripts/brigada"
            subprocess.run([sys.executable, "-IB", scripts / "test-manage.py"], cwd=ROOT, check=True)
            for test in ("test-install.sh", "test-live.sh"):
                subprocess.run([scripts / test], cwd=ROOT, check=True)
        else:
            recipe(args, options)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode if error.returncode > 0 else 128 - error.returncode)
    except (OSError, ValueError) as error:
        sys.exit(str(error))
