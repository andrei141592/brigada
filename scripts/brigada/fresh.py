"""Replace only the calling Codex or Claude Code conversation through the Brigada launcher."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

LAUNCHER = Path(__file__).with_name("launcher")
IDLE = {"idle", "done"}
# Each CLI exports its own conversation ID to the commands it runs.
THREAD_ENV = {"codex": "CODEX_THREAD_ID", "claude": "CLAUDE_CODE_SESSION_ID"}
SGR = re.compile(r"\x1b\[([0-9;:]*)m")
ESCAPE = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def run(*args):
    return subprocess.check_output([LAUNCHER, *args], text=True, timeout=5,
                                   stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def api(*args):
    return json.loads(run(*args))["result"]


def pane(pane_id):
    return api("pane", "get", pane_id)["pane"]


def thread(info):
    session = info.get("agent_session") or {}
    return session.get("value") if session.get("kind") == "id" else None


def identity(info):
    return tuple(info[k] for k in ("workspace_id", "tab_id", "pane_id", "terminal_id"))


def origin():
    env = os.environ
    require(env.get("HERDR_SESSION") == "brigada" and env.get("HERDR_PANE_ID")
            and any(env.get(name) for name in THREAD_ENV.values()),
            "Rulează dintr-o conversație Codex sau Claude Code din Brigada.")
    info = pane(env["HERDR_PANE_ID"])
    # The pane decides which ID counts, so a nested agent cannot pose as the source.
    expected = env.get(THREAD_ENV.get(info.get("agent"), ""))
    require(expected and thread(info) == expected
            and info["workspace_id"] == env.get("HERDR_WORKSPACE_ID")
            and info["tab_id"] == env.get("HERDR_TAB_ID"), "Conversația sursă nu corespunde.")
    return info


def screen_tail(info):
    return run("pane", "read", info["pane_id"], "--source", "detection",
               "--format", "text", "--lines", "12")


def empty_prompt(screen):
    prompt = next((line for line in reversed(screen.splitlines()) if line.startswith("›")), "")
    return prompt.rstrip() == "› Ask Codex to do anything"


def cells(line):
    """Printable characters of a styled line, each with its dim and inverse flags."""
    dim = inverse = False
    result = []
    end = 0
    for match in ESCAPE.finditer(line):
        result += [(c, dim, inverse) for c in line[end:match.start()]]
        end = match.end()
        style = SGR.fullmatch(match.group())
        if not style:
            continue
        codes = iter(style[1].split(";"))
        for code in codes:
            if code in ("38", "48", "58"):
                # Skip color arguments, where 2 and 7 are not styles.
                for _ in range({"2": 3, "5": 1}.get(next(codes, ""), 0)):
                    next(codes, None)
            elif code in ("", "0"):
                dim = inverse = False
            elif code in ("2", "22"):
                dim = code == "2"
            elif code in ("7", "27"):
                inverse = code == "7"
    return result + [(c, dim, inverse) for c in line[end:]]


def empty_claude_prompt(screen):
    """True if the input box is empty or holds only Claude's dim suggestion."""
    rows = [cells(line.rstrip("\r")) for line in screen.splitlines()]
    text = ["".join(c for c, _, _ in row) for row in rows]
    top = next((i for i in range(len(text)-1, 0, -1)
                if text[i].startswith("❯") and text[i-1].startswith("────")), None)
    if top is None:
        return False
    bottom = next((i for i in range(top+1, len(text)) if text[i].startswith("────")), None)
    if bottom is None:
        return False
    typed = [c for c in rows[top][1:] + sum(rows[top+1:bottom], []) if not c[0].isspace()]
    if len(typed) > 1 and typed[0][2]:
        # The cursor covers the first suggested letter.
        typed = typed[1:]
    return all(dim for _, dim, _ in typed)


def codex_editor(screen):
    """Read the last editor and its own footer, never a quote above it."""
    lines = screen.splitlines()
    prompt = next((i for i in reversed(range(len(lines))) if lines[i].startswith("›")), None)
    if prompt is None:
        return None, None
    for line in lines[prompt+1:]:
        match = re.search(r"(?:^  | · )Context (\d+)% used", line)
        if match:
            return lines[prompt], int(match[1])
    return lines[prompt], None


def source_empty(info):
    if info.get("agent") == "claude":
        return empty_claude_prompt(run("pane", "read", info["pane_id"], "--source", "recent",
                                       "--format", "ansi", "--lines", "40"))
    # A user can type the exact placeholder. Only Codex renders it dim.
    screen = run("pane", "read", info["pane_id"], "--source", "recent",
                 "--format", "ansi", "--lines", "12")
    for line in reversed(screen.splitlines()):
        row = cells(line)
        if row and row[0][0] == "›":
            return (empty_prompt("".join(c for c, _, _ in row))
                    and all(dim for c, dim, _ in row[1:] if not c.isspace()))
    return False


def matches_destination(info, project, old, agent):
    # PaneInfo omits optional fields while the agent starts in the shell.
    cwd = info.get("foreground_cwd") or info.get("cwd")
    return (info.get("agent") == agent and info["workspace_id"] == old["workspace_id"]
            and info["terminal_id"] != old["terminal_id"] and thread(info) != thread(old)
            and bool(cwd) and Path(cwd).resolve() == project)


def ready(info, project, old, agent):
    if info.get("agent_status") not in IDLE or not matches_destination(info, project, old, agent):
        return False
    # Some installs publish the thread ID only after the first real prompt.
    screen = screen_tail(info)
    if agent == "claude":
        # A selection arrow in a dialog is not an empty input box.
        lines = screen.splitlines()
        return any(line.strip() == "❯" and lines[i-1].startswith("────")
                   and lines[i+1].startswith("────")
                   for i, line in enumerate(lines) if 0 < i < len(lines)-1)
    prompt, used = codex_editor(screen)
    return used == 0 and empty_prompt(prompt)


def resume(old, project, pane_id, terminal_id):
    require(pane_id != old["pane_id"], "Destinația este panoul sursă.")
    target = pane(pane_id)
    require(target["pane_id"] == pane_id and target["terminal_id"] == terminal_id
            and ready(target, project, old, "codex"), "Tabul existent nu mai este o destinație liberă.")
    return target


def start(old, project, agent):
    result = api("tab", "create", "--no-focus", "--workspace", old["workspace_id"],
                 "--cwd", str(project), "--label", project.name, "--env", f"BRIGADA_START_AGENT={agent}")
    created = result["root_pane"]
    require(created["pane_id"] != old["pane_id"], "Panou nou invalid.")
    deadline = time.monotonic() + 30
    configuring = False
    while time.monotonic() < deadline:
        time.sleep(.4)
        new = pane(created["pane_id"])
        require(identity(new) == identity(created), "Panoul nou a fost schimbat.")
        if ready(new, project, old, agent):
            return new
        if configuring:
            require(matches_destination(new, project, old, agent),
                    "Claude Code a fost închis sau schimbat. Sursa rămâne deschisă.")
        elif agent == "claude" and matches_destination(new, project, old, agent):
            # Claude can report idle during onboarding, authentication or folder trust.
            # Show the actual CLI and leave all choices to the user.
            current = origin()
            require(identity(current) == identity(old), "Sursa s-a schimbat.")
            if current["focused"]:
                api("tab", "focus", new["tab_id"])
            configuring = True
            deadline = time.monotonic() + 180
            print(f"Aștept promptul Claude Code în {new['pane_id']}. "
                  "Finalizează configurarea dacă apare.", file=sys.stderr, flush=True)
    if configuring:
        raise RuntimeError(f"Claude Code nu are promptul liber în {new['pane_id']} după 3 minute. "
                           "Sursa rămâne deschisă.")
    raise RuntimeError(f"Tabul {agent} nu e gata. Verifică tabul nou. Sursa rămâne deschisă.")


def checked_target(old, new, project, wait_focus=False, *, created=False):
    # A background tab can briefly lose the footer during startup or resize.
    # Retry missing evidence, never a changed identity or new task.
    for attempt in range(60):
        if attempt:
            time.sleep(.25)
            current = origin()
            require(identity(current) == identity(old) and current["agent_status"] in IDLE,
                    "Sursa s-a schimbat sau a primit o sarcină nouă.")
            require(source_empty(current), "Promptul sursă nu mai este liber.")
        target = pane(new["pane_id"])
        require(identity(target) == identity(new), "Panoul destinație s-a schimbat.")
        require(not thread(new) or thread(new) == thread(target), "Conversația destinație s-a schimbat.")
        require(target.get("agent_status") in IDLE, "Destinația nu mai este inactivă.")
        require(matches_destination(target, project, old, new["agent"]),
                "Agentul sau proiectul destinației s-a schimbat.")
        if new["agent"] == "codex":
            prompt, used = codex_editor(screen_tail(target))
            if prompt is None:
                reason = "Promptul Codex destinație nu este vizibil."
                continue
            # start() verified an empty editor before returning. This pane
            # survives, so subsequent unsent input there is safe to keep.
            # An existing --reuse destination must remain empty throughout.
            if not created:
                require(empty_prompt(prompt), "Promptul Codex destinație conține text.")
            if used is None:
                reason = "Procentul de context al destinației nu este vizibil."
                continue
            require(used == 0, "Contextul destinației nu mai este 0%.")
        elif not ready(target, project, old, new["agent"]):
            reason = "Promptul Claude Code destinație nu este liber."
            continue
        if not wait_focus or target["focused"]:
            return
        reason = "Focusul nu a fost transferat."
    raise RuntimeError(reason)


def settled_source(old, observations):
    # The completion hook can precede the CLI's final prompt repaint.
    # A new task or different identity cancels the transfer immediately.
    stable = 0
    for _ in range(16):
        current = origin()
        require(identity(current) == identity(old), "Sursa s-a schimbat.")
        require(current["agent_status"] in IDLE, "Sursa a primit o sarcină nouă.")
        stable = stable + 1 if source_empty(current) else 0
        if stable == observations:
            return current
        time.sleep(.25)
    raise RuntimeError("Promptul sursă nu este liber sau conține o ciornă.")


def finish(old, new, project, *, created=False):
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        time.sleep(.6)
        current = origin()
        require(identity(current) == identity(old), "Sursa s-a schimbat.")
        if current["agent_status"] not in IDLE:
            continue
        settled_source(old, 2)
        checked_target(old, new, project, created=created)
        current = settled_source(old, 1)
        if current["focused"]:
            api("tab", "focus", new["tab_id"])
            checked_target(old, new, project, wait_focus=True, created=created)
        current = origin()
        require(identity(current) == identity(old) and current["agent_status"] in IDLE,
                "Sursa a primit o sarcină nouă.")
        require(source_empty(current), "Mesaj nesalvat în panoul sursă.")
        api("pane", "close", old["pane_id"])
        return
    raise RuntimeError("Sursa este încă activă.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--agent", choices=("codex", "claude"), default="codex",
                        help="Agent for the new conversation (default: codex)")
    parser.add_argument("--replace", action="store_true", help="Replace this conversation after the turn ends")
    parser.add_argument("--reuse", nargs=2, metavar=("PANE", "TERMINAL"),
                        help="Finish an interrupted transfer to an existing empty Codex tab")
    args = parser.parse_args()
    if args.reuse and not args.replace:
        parser.error("--reuse requires --replace")
    if args.reuse and args.agent != "codex":
        parser.error("--reuse requires a verifiably fresh Codex tab")
    old = origin()
    require(old.get("cwd"), "Directorul sursă nu este disponibil.")
    project = Path(old["cwd"]).resolve(strict=True)
    state = next((p / "PROJECT_STATE.md" for p in (project, *project.parents)
                  if (p / "PROJECT_STATE.md").is_file()), None)
    require(state and state.stat().st_size, "Actualizează PROJECT_STATE.md înainte de transfer.")
    if not args.replace:
        print(json.dumps(dict(pane=old["pane_id"], project=str(project), state=str(state), agent=args.agent)))
        return
    directory = Path(os.environ.get("XDG_STATE_HOME") or Path.home()/".local/state") / "brigada"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (directory / (old["terminal_id"] + ".fresh")).open("a+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        lock.seek(0)
        lock.truncate()
        new = resume(old, project, *args.reuse) if args.reuse else start(old, project, args.agent)
        # Let the agent finish its reply and flush its history before closing it.
        if os.fork():
            print(json.dumps(dict(agent=args.agent, ready=new["pane_id"], replacing=old["pane_id"],
                                  after="turn_end")))
            return
        os.setsid()
        with open(os.devnull, "r+") as null:
            for fd in (0, 1, 2):
                os.dup2(null.fileno(), fd)
        try:
            finish(old, new, project, created=not args.reuse)
            lock.write("completed\n")
        except RuntimeError as exc:
            lock.write(f"retained: {exc}\n")
        except Exception as exc:
            lock.write(f"retained: {type(exc).__name__}\n")
        lock.flush()
        os._exit(0)


if __name__ == "__main__":
    try:
        main()
    except BlockingIOError:
        sys.exit("Transfer deja pornit.")
    except RuntimeError as exc:
        sys.exit(str(exc))
    except KeyError as exc:
        sys.exit(f"Câmp lipsă în răspunsul Brigada: {exc}. Sursa rămâne deschisă.")
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(f"Transfer oprit ({type(exc).__name__}). Sursa rămâne deschisă.")
