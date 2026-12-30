#!/usr/bin/env bash
# Run from the repository root with a release build, Python 3 and tmux.
set -euo pipefail
root=$(mktemp -d /var/tmp/brigada-live-XXXXXXXX)
name=${root##*/}
unset BRIGADA_CONFIG_PATH BRIGADA_SOURCE HERDR_CONFIG_PATH HERDR_SESSION HERDR_SOCKET_PATH HERDR_CLIENT_SOCKET_PATH HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID
export HOME=$root XDG_DATA_HOME=$root/data XDG_CONFIG_HOME=$root/config XDG_STATE_HOME=$root/state
lib=$HOME/.local/lib/brigada
mkdir -p "$lib" "$HOME/.config/brigada" "$XDG_CONFIG_HOME/brigada"
cp scripts/brigada/{launcher,ui.py} "$lib/"
cp target/release/herdr "$lib/brigada"
printf '[experimental]\nallow_nested = true\n[terminal]\ndefault_shell = "/bin/bash"\n[ui.sidebar.agents]\nrows = [["state_icon", "machine", "tab"], ["agent"]]\n' >"$HOME/.config/brigada/config.toml"
outer(){ tmux -L "$name" -f /dev/null "$@"; }
app(){ "$lib/launcher" "$@"; }
cleanup(){
    app --confirm-stop session stop brigada >/dev/null 2>&1 || :
    app session delete brigada >/dev/null 2>&1 || :
    outer kill-session 2>/dev/null || :
    python3 -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
trap cleanup EXIT
usage="$XDG_STATE_HOME/omarchy/agents/usage"
export BRIGADA_VOXCLI_DIR="$HOME/voice"
mkdir -p "$usage" "$BRIGADA_VOXCLI_DIR"
export BRIGADA_PROJECTS_DIR="$HOME/work"
export CLAUDE_CONFIG_DIR="$HOME/.claude"
export CODEX_HOME="$HOME/.codex"
mkdir -p "$CODEX_HOME/sessions"
python3 -IS - "$CODEX_HOME/sessions/rollout-test.jsonl" <<'PY_REPORT'
import json, sys, datetime as dt
from pathlib import Path
with open(sys.argv[1], "w") as out:
    for name, age, tokens in [("sample",0,1000000),("demo",6,2000000)] + [
            ("extra"+str(i),1,100000) for i in range(4)]:
        now = dt.datetime.now().astimezone() - dt.timedelta(days=age)
        print(json.dumps(dict(type="turn_context",payload=dict(cwd=str(Path.home()/"work"/name)))), file=out)
        print(json.dumps(dict(type="token_usage_record", timestamp=now.isoformat(),
                              payload=dict(usage=dict(total_tokens=tokens)))), file=out)
folder = Path.home()/".claude/projects/sample"
folder.mkdir(parents=True)
event = dict(type="assistant", timestamp=dt.datetime.now().astimezone().isoformat(),
             cwd=str(Path.home()/"work/sample"), message=dict(id="msg_test", usage=dict(input_tokens=600000)))
(folder/"session.jsonl").write_text((json.dumps(event) + "\n") * 2)
PY_REPORT
cat >"$BRIGADA_VOXCLI_DIR/mic_route.py" <<'PY_MIC'
from pathlib import Path
def settings(history):
    return dict(name="main", label="Test headset", fallback="other", fallbackLabel="Test internal")
def resolve(prefs):
    return prefs["fallback" if (Path.home() / "fallback").exists() else "name"]
PY_MIC
printf '{"id":"codex","resetCredits":{"available":1,"nextExpiresAt":"%s"},"recentDays":[{"date":"%s","messageCount":12345678}],"limitsFetchedAt":%s,"limits":[{"label":"Weekly","percent":0.42,"resetsAt":"%s"}]}\n' \
    "$(date -u -d '+1 day' +%FT%TZ)" "$(date +%F)" "$(date +%s000)" "$(date -u -d '+2 days' +%FT%TZ)" >"$usage/codex.json"
python3 -IS - "$usage/codex.json" <<'PY_HISTORY'
import datetime, json, pathlib, sys
file = pathlib.Path(sys.argv[1])
data = json.loads(file.read_text())
data["recentDays"] = [{"date":str(datetime.date.today()-datetime.timedelta(days=n)),
                      "messageCount":12345678} for n in range(6,-1,-1)]
file.write_text(json.dumps(data, separators=(",",":")))
PY_HISTORY
# Keep refresh requests inside the disposable HOME, including during reloads.
mkdir -p "$root/bin"
cat >"$root/bin/omarchy-shell" <<'MOCK'
#!/bin/sh
set -eu
test "$*" = "omarchy.agents refresh"
echo requested >>"$HOME/requests"
file="$XDG_STATE_HOME/omarchy/agents/usage/codex.json"
sed 's/"percent":0\.43/"percent":0.42/' "$file" >"$HOME/next"
mv "$HOME/next" "$file"
MOCK
chmod +x "$root/bin/omarchy-shell"
export PATH="$root/bin:$PATH"
app config check
outer new-session -d -x 120 -y 60 -c "$root" "$lib/launcher; exec bash --norc"
for i in {1..80}; do
    if app pane list >"$root/list" 2>/dev/null; then break; fi
    sleep .1
done
id=$(python3 -c 'import json,sys; p=json.load(sys.stdin)["result"]["panes"][0]; assert p["cwd"]==sys.argv[1]; print(p["pane_id"])' "$root" <"$root/list")
app pane process-info --pane "$id" | grep -q bash
app pane run "$id" 'echo $$ > worker; while :; do echo tick >> heartbeat; sleep .1; done'
app pane report-agent "$id" --source test-live --agent codex --state working
sleep .5
# Dismiss the first-run onboarding and optional integrations dialog.
outer send-keys Enter
sleep .2
outer send-keys Escape
sleep .3
# SGR mouse motion over the check mark must never close the worker.
outer capture-pane -p >"$root/screen"
if grep -q '✓' "$root/screen"; then exit 1; fi
y=$(awk '/^ *codex *│/{print NR;exit}' "$root/screen")
test -n "$y"
outer send-keys -l "$(printf '\033[<35;5;%sM' "$y")"
sleep .3
outer capture-pane -p >"$root/screen"
if grep -Eq 'Închide|✓' "$root/screen"; then exit 1; fi
near=$(python3 -c 'import sys; print(open(sys.argv[1]).readlines()[int(sys.argv[2])-1].index("│")-3)' "$root/screen" "$y")
outer send-keys -l "$(printf '\033[<35;%s;%sM' "$near" "$y")"
sleep .3
outer capture-pane -p >"$root/screen"
read -r x y < <(python3 - "$root/screen" <<'PY_HOVER'
import sys
for y, line in enumerate(open(sys.argv[1]), 1):
    if '✓' in line:
        print(line.index('✓') + 1, y)
        break
PY_HOVER
)
outer send-keys -l "$(printf '\033[<35;%s;%sM' "$x" "$y")"
sleep .3
outer capture-pane -p | grep -q 'Închide'
app pane get "$id" | grep -q working
outer send-keys -l "$(printf '\033[<35;%s;%sM' "1" "$((y - 1))")"
sleep .3
if outer capture-pane -p | grep -Eq 'Închide|✓'; then exit 1; fi
close_col=$x
echo 'Close hover OK'
# Atomic replacements must surface well before the minute fallback.
wait_text(){
    for i in {1..30}; do
        outer capture-pane -p >"$root/screen"
        if grep -Fq "$1" "$root/screen"; then return 0; fi
        sleep .1
    done
    echo "Missing text: $1" >&2
    return 1
}
wait_text '42% weekly used'
wait_text 'FREE RESET'
wait_text 'Pace weekly    -29 pp'
wait_text 'Today goal'
wait_text 'Still need'
wait_text 'Last 3d avg     12.3M'
wait_text '1.60M 100%'
project_period(){
    local col row
    read -r col row < <(python3 - "$root/screen" "$1" <<'PY_PERIOD'
import sys
for y, line in enumerate(open(sys.argv[1]), 1):
    if ('Projects' in line or '~Time' in line) and 'Today' in line:
        print(line.index(sys.argv[2]) + 1, y)
        break
PY_PERIOD
)
    outer send-keys -l "$(printf '\033[<0;%s;%sM\033[<0;%s;%sm' "$col" "$row" "$col" "$row")"
}
project_period 7d
wait_text '2.00M  50%'
grep -Eq '^ *Projects +\(6\) +Today 7d' "$root/screen"
row=$(awk '/2.00M/{print NR;exit}' "$root/screen")
outer send-keys -l "$(printf '\033[<65;4;%sM' "$row")"
wait_text 'extra3'
project_period Today
wait_text '1.60M 100%'
grep -Eq '^ *Projects +Today 7d' "$root/screen"
wait_text '12.3M'
wait_text 'Test headset'
python3 - "$root/screen" <<'PY_SPACING'
import sys
lines = [line.split("│", 1)[0].strip() for line in open(sys.argv[1])]
for heading in ("Codex", "FREE RESET", "Projects", "Tokens ·", "VoxCLI · Mic"):
    row = next(i for i, line in enumerate(lines) if line.startswith(heading))
    assert not lines[row-1], heading
assert not lines[lines.index("Test headset")+1]
assert sum("12.3M" in line for line in lines) == 8
PY_SPACING
# Match Nexus geometry with two provider histories and a full projects list.
outer resize-window -y 88
project_period 7d
wait_text '2.00M  50%'
python3 -IS - "$usage" <<'PY_PROVIDER'
import json, pathlib, sys
directory = pathlib.Path(sys.argv[1])
data = json.loads((directory / "codex.json").read_text())
data.update(id="claude", limitsStale=True)
from datetime import datetime, timedelta, timezone
data["limits"].append(dict(label="Session (5-hour)", percent=0.93,
                           resetsAt=(datetime.now(timezone.utc)+timedelta(hours=2)).isoformat()))
del data["resetCredits"]
for day in data["recentDays"]:
    day["messageCount"] = 2000000
(directory / "claude.json").write_text(json.dumps(data))
PY_PROVIDER
wait_text 'Claude · 7d'
grep -q '~93% session used' "$root/screen"
grep -q 'Session reset ' "$root/screen"
grep -q 'Codex · 7d' "$root/screen"
test "$(grep -Ec '^ *[0-9]{2}/[0-9]{2} +12[.]3M' "$root/screen")" = 7
test "$(grep -Ec '^ *[0-9]{2}/[0-9]{2} +2[.]0M' "$root/screen")" = 7
grep -q 'Test headset' "$root/screen"
grep -q 'agents +' "$root/screen"
echo 'Both daily histories, projects, microphone and agents visible'
rm "$usage/claude.json"
wait_text 'Tokens · 7d'
project_period Today
outer resize-window -y 60
wait_text '1.60M 100%'
touch "$HOME/fallback"
sed 's/"percent":0\.42/"percent":0.43/' "$usage/codex.json" >"$root/next"
mv "$root/next" "$usage/codex.json"
wait_text '43% weekly used'
x=$(python3 -c 'import sys;print(open(sys.argv[1]).readline().index("Refresh")+4)' "$root/screen")
for i in 1 2; do
    outer send-keys -l "$(printf '\033[<0;%s;1M\033[<0;%s;1m' "$x" "$x")"
done
wait_text '42% weekly used'
grep -q 'sent' "$root/screen"
test "$(wc -l <"$root/requests")" -eq 1
for i in {1..60}; do
    if outer capture-pane -p | grep -q 'Test internal'; then break; fi
    sleep .1
done
wait_text 'Test internal'
echo 'Quota watcher, manual refresh and VoxCLI route OK'
client(){ app reload-ui --status | python3 -c 'import json,sys;print(json.load(sys.stdin)["client_pid"])'; }
server(){ python3 - "$XDG_CONFIG_HOME" <<'PY'
import socket,struct,sys
s=socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1]+'/herdr/sessions/brigada/herdr.sock')
print(struct.unpack('3i',s.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,12))[0])
PY
}
old=$(client)
initial=$(server)
worker=$(cat "$root/worker")
if app server stop || app session stop brigada || app reload-ui --install /bin/false; then exit 1; fi
test "$(client)" = "$old"
lines=$(wc -l <"$root/heartbeat")
# A newly enabled prompt archive appears on attachment.
python3 -ISB scripts/brigada/prompts.py init --since 2020-01-01T00:00:00Z
python3 -ISB - <<'PY_WORDS'
import os, sqlite3
from datetime import datetime, timedelta, timezone
with sqlite3.connect(os.environ["XDG_DATA_HOME"] + "/brigada/prompts.sqlite3") as db:
    for index, (project, agent, age, prompt) in enumerate([
        ("alpha","codex",0,"Bună ziua!"), ("alpha","claude",0,"într-un test"),
        ("beta","claude",1,"încă două"), ("old","codex",7,"expired")]):
        when = datetime.combine(datetime.now().date() - timedelta(days=age), datetime.min.time())
        db.execute("INSERT INTO prompts VALUES(NULL,?,?,?,?,?,?,?)",
                   ("/work/"+project, "/work", when.astimezone(timezone.utc).isoformat(timespec="microseconds"),
                    agent, "session", str(index), (prompt + " ") * 500))
PY_WORDS
app reload-ui --install target/release/herdr
wait_text 'Tokens ~Time'
project_period ~Time
wait_text '~Time · 7d'
grep -Eq '^ *alpha +40m 100%' "$root/screen"
grep -Eq '^ *~Time · 7d +1h' "$root/screen"
grep -Eq '^ *[0-9]{2}/[0-9]{2} +40m █' "$root/screen"
if grep -q 'Tokens ·' "$root/screen"; then exit 1; fi
project_period 7d
wait_text 'beta'
grep -Eq '^ *alpha +40m +67%' "$root/screen"
grep -Eq '^ *beta +20m +33%' "$root/screen"
printf '%s\n' '{"multiplier":1}' >"$XDG_CONFIG_HOME/brigada/prompt-time.json"
project_period ~Time
wait_text '13m'
grep -Eq '^ *~Time · 7d +20m' "$root/screen"
rm "$XDG_CONFIG_HOME/brigada/prompt-time.json"
project_period ~Time
wait_text '40m'
project_period Tokens
wait_text '2.00M  50%'
wait_text 'Tokens · 7d'
echo 'Estimated time and Tokens switch projects and daily history OK'
test "$(client)" != "$old"
test "$(server)" = "$initial"
test "$(wc -l <"$root/heartbeat")" -gt "$lines"
kill -0 "$worker"
app pane get "$id" | grep -q working
echo "UI $old -> $(client), server $initial and worker $worker stayed alive"
# A shell inside the same session initiates a second reload.
old=$(client)
app pane split "$id" --direction right --no-focus --cwd "$root" >"$root/split"
other=$(python3 -c 'import json,sys;print(json.load(sys.stdin)["result"]["pane"]["pane_id"])' <"$root/split")
app pane run "$other" "$lib/launcher reload-ui >$root/inside && touch $root/done"
for i in {1..80}; do test ! -f "$root/done" || break; sleep .1; done
test -f "$root/done"
test "$(client)" != "$old"
test "$(server)" = "$initial"
kill -0 "$worker"
app pane get "$id" | grep -q working
echo "Inside reload OK, server $initial unchanged"
# A broken UI can pass the version check but fail at first attach.
cat >"$root/bad-ui" <<EOF_BAD
#!/bin/sh
if [ "\$1" = client ]; then exit 1; fi
exec "$PWD/target/release/herdr" "\$@"
EOF_BAD
if app reload-ui --install "$root/bad-ui"; then exit 1; fi
cmp "$lib/brigada" target/release/herdr
test "$(server)" = "$initial"
kill -0 "$worker"
sleep .4
client >/dev/null
outer capture-pane -p | grep -q 'agents +'
outer capture-pane -p >"$root/screen"
grep -q 'AI Quota' "$root/screen"
grep -q '42% weekly used' "$root/screen"
grep -q 'Weekly reset ' "$root/screen"
! grep -q '^ *spaces *$' "$root/screen" || exit 1
echo 'Rollback and AI Quota OK'

# Drag a second agent onto the first check. The original process must survive.
app pane report-agent "$other" --source test-live --agent claude --state working
sleep .5
outer capture-pane -p >"$root/screen"
row_for(){ awk -v agent="$1" '$1==agent {print NR;exit}' "$root/screen"; }
first=$(row_for codex)
second=$(row_for claude)
test -n "$first" && test -n "$second"
# Changing focus must leave both active rows at their original coordinates.
focus_row(){
    outer send-keys -l "$(printf '\033[<0;5;%sM\033[<0;5;%sm' "$1" "$1")"
    sleep .4
    app pane get "$2" | jq -e '.result.pane.focused' >/dev/null
    outer capture-pane -p >"$root/screen"
    test "$(row_for codex)" = "$first"
    test "$(row_for claude)" = "$second"
}
focus_row "$second" "$other"
focus_row "$first" "$id"
echo 'Grouped clicks preserve active row order OK'
outer send-keys -l "$(printf '\033[<0;5;%sM\033[<32;%s;%sM\033[<0;%s;%sm' "$second" "$close_col" "$((first-1))" "$close_col" "$((first-1))")"
sleep .4
outer capture-pane -p >"$root/screen"
test "$(row_for claude)" = "$first"
test "$(row_for codex)" = "$second"
app pane get "$other" | grep -q working
app pane get "$id" | grep -q working
kill -0 "$worker"
echo 'Grouped drag across close button OK'
# Park Claude in blank space, then drag it back onto Codex.
drag_agent(){
    outer send-keys -l "$(printf '\033[<0;5;%sM\033[<32;5;%sM\033[<0;5;%sm' "$1" "$2" "$2")"
    sleep .4
    outer capture-pane -p >"$root/screen"
}
parking_row(){ awk '/┈┈┈/ {print NR;exit}' "$root/screen"; }
test "$(parking_row)" -gt "$second"
drag_agent "$first" "$(($(parking_row)+1))"
test "$(row_for codex)" -lt "$(parking_row)"
test "$(row_for claude)" -gt "$(parking_row)"
app pane get "$other" | grep -q working
# Inspecting the parked pane must not pull the agent back above the divider.
parked_row=$(row_for claude)
outer send-keys -l "$(printf '\033[<0;5;%sM\033[<0;5;%sm' "$parked_row" "$parked_row")"
sleep 1.2
app pane get "$other" | jq -e '.result.pane.focused' >/dev/null
outer capture-pane -p >"$root/screen"
test "$(row_for claude)" -gt "$(parking_row)"
echo 'Inspecting parked agent leaves it parked OK'
drag_agent "$(row_for claude)" "$(row_for codex)"
test "$(row_for claude)" = "$first"
test "$(row_for codex)" = "$second"
test "$(parking_row)" -gt "$second"
kill -0 "$worker"
echo 'Grouped parking and return OK'
# A hidden check only focuses. A drag away and back from a visible check
# cancels the click. Only a separate, stationary click can close this pane.
check_row=$((first-1))
click_check(){
    outer send-keys -l "$(printf '\033[<0;%s;%sM\033[<0;%s;%sm' "$close_col" "$check_row" "$close_col" "$check_row")"
    sleep .4
}
hover_check(){
    outer send-keys -l "$(printf '\033[<35;%s;%sM' "$close_col" "$check_row")"
    wait_text 'Închide'
}
click_check
app pane get "$other" | jq -e '.result.pane.focused' >/dev/null
hover_check
outer send-keys -l "$(printf '\033[<0;%s;%sM\033[<32;6;%sM\033[<0;%s;%sm' "$close_col" "$check_row" "$check_row" "$close_col" "$check_row")"
sleep .4
app pane get "$other" | grep -q working
hover_check
click_check
app pane list | jq -e --arg id "$id" '[.result.panes[].pane_id] == [$id]' >/dev/null
kill -0 "$worker"
echo 'Hidden, dragged and stationary check OK'
