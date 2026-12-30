#!/usr/bin/env bash
# Real Codex 0.180.0 against a loopback Responses fixture, in a private compositor.
set -euo pipefail
if [[ ${1:-} != isolated || -n ${HOME:-} ]]; then
    exec env -i PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=xterm-256color HERDR_ENV=1 bash "$0" isolated "${1:-picker}" "${BRIGADA_TEST_PICKER:-$PWD/scripts/brigada/brigada-project-shell}"
fi
for tool in tmux sway magick wl-copy codex python3; do command -v "$tool" >/dev/null; done
test -x target/release/herdr
root=$(mktemp -d /var/tmp/brigada-codex-XXXXXXXX)
name=${root##*/}
export HOME=$root XDG_CONFIG_HOME=$root/config XDG_STATE_HOME=$root/state
export XDG_RUNTIME_DIR=$root/runtime
lib=$HOME/.local/lib/brigada
outer(){ tmux -L "$name" -f /dev/null "$@"; }
app(){ "$lib/launcher" "$@"; }
cleanup(){
    app --confirm-stop session stop brigada >/dev/null 2>&1 || :
    app session delete brigada >/dev/null 2>&1 || :
    outer kill-session 2>/dev/null || :
    for pid in "${mock:-}" "${sw:-}"; do
        if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
    done
    python3 -IS -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
trap cleanup EXIT
mkdir -m 700 "$XDG_RUNTIME_DIR"
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
unset WAYLAND_DISPLAY DISPLAY SWAYSOCK
printf 'output * resolution 1200x900\n' >"$XDG_RUNTIME_DIR/sway.conf"
sway -c "$XDG_RUNTIME_DIR/sway.conf" >"$XDG_RUNTIME_DIR/log" 2>&1 &
sw=$!
mkdir -p "$lib" "$HOME/.config/brigada"
cp scripts/brigada/{launcher,ui.py,fresh.py,codex.bash,claude.bash} "$lib/"
cp target/release/herdr "$lib/brigada"
printf '[experimental]\nallow_nested = true\n[terminal]\ndefault_shell = "/bin/bash"\n[ui.sidebar.agents]\nrows = [["state_icon", "machine", "tab"], ["agent"]]\n' >"$HOME/.config/brigada/config.toml"
if [[ $2 == claude-setup || $2 == claude || $2 == fresh || $2 == reuse || $2 == from-claude ]]; then
    if [[ $2 == claude || $2 == claude-setup ]]; then
        command -v claude >/dev/null
        export ANTHROPIC_BASE_URL=http://127.0.0.1:1 ANTHROPIC_AUTH_TOKEN=fixture
        export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
        if [[ $2 == claude ]]; then
            printf '{"hasCompletedOnboarding":true,"projects":{"%s":{"hasTrustDialogAccepted":true}}}' "$root" >"$HOME/.claude.json"
        fi
    fi
    install -m755 "$3" "$root/picker"
    export HERDR_SKIP_PICKER=1
    sed -i "s|/bin/bash|$root/picker|" "$HOME/.config/brigada/config.toml"
fi
(cd "$root"; exec python3 -IS - >server-log 2>&1 <<'PY'
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import time

class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        if self.headers.get("content-encoding") == "zstd":
            from compression import zstd
            body = zstd.decompress(body)
        self.send_response(200)
        self.send_header("Content-type", "text/event-stream")
        self.end_headers()

        def event(kind, **data):
            data["type"] = kind
            self.wfile.write(f"event: {kind}\ndata: {json.dumps(data)}\n\n".encode())
            self.wfile.flush()

        rid = str(time.time_ns())
        if "/v1/messages" in self.path:
            if b"hold-turn" in body and b"continue-test" not in body:
                Path("held").touch()
                time.sleep(40)
                return
            event("message_start", message=dict(id=rid, type="message", role="assistant", content=[],
                  model="claude-opus-4-6", usage=dict(input_tokens=50000, output_tokens=0)))
            event("content_block_start", index=0, content_block=dict(type="text",text=""))
            event("content_block_delta", index=0, delta=dict(type="text_delta",text="Test ready."))
            event("content_block_stop", index=0)
            event("message_delta", delta=dict(stop_reason="end_turn"), usage=dict(output_tokens=3))
            event("message_stop")
            return
        event("response.created", response=dict(id=rid, status="in_progress", object="response"))
        if b"hold-turn" in body and not Path("held").exists():
            Path("held").touch()
            time.sleep(40)
            return
        if b"data:image/" in body and not Path("asked").exists():
            Path("asked").touch()
            question = {"title": "Test choice?", "options": ["alpha", "bravo"]}
            item = dict(type="function_call", id="fc_1", call_id="call_1", status="completed",
                        name="request_user_input_async", arguments=json.dumps({"questions":[question]}))
        else:
            if b"call_1" in body:
                time.sleep(6)
            item = dict(type="message", id="msg_1", role="assistant", status="completed",
                        content=[dict(type="output_text", text="Test ready.")])
        event("response.output_item.added", output_index=0, item=item)
        event("response.output_item.done", output_index=0, item=item)
        event("response.completed", response=dict(id=rid, status="completed", object="response",
              output=[item], usage=dict(input_tokens=4000, output_tokens=200, total_tokens=4200)))

server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
Path("port").write_text(str(server.server_port))
server.serve_forever()
PY
) &
mock=$!
for i in {1..50}; do test ! -s "$root/port" || break; sleep .1; done
test -s "$root/port"
if [[ $2 == stop-claude || $2 == from-claude || $2 == cut-line-claude ]]; then
    export ANTHROPIC_BASE_URL="http://127.0.0.1:$(cat "$root/port")" ANTHROPIC_AUTH_TOKEN=fixture
    export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
    printf '{"hasCompletedOnboarding":true,"projects":{"%s":{"hasTrustDialogAccepted":true}}}' "$root" >"$HOME/.claude.json"
fi
if [[ $2 == stop-claude ]]; then
    mkdir -p "$HOME/.claude"
    cp scripts/brigada/claude-context.py "$lib/"
    jq -n --arg cmd "python3 -ISB $lib/claude-context.py | jq -r '.context_window.used_percentage'" \
        '{statusLine:{type:"command",command:$cmd}}' >"$HOME/.claude/settings.json"
fi
export WAYLAND_DISPLAY=wayland-1
for i in {1..50}; do test ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || break; sleep .1; done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || { tail "$XDG_RUNTIME_DIR/log"; exit 1; }
magick -size 1600x1000 xc:teal "$root/test.png"
wl-copy -t image/png 2>/dev/null < "$root/test.png"
export CODEX_HOME=$HOME/.codex
mkdir -p "$CODEX_HOME"
cat >"$CODEX_HOME/config.toml" <<EOF
model_provider="isolated"
model="gpt-6.3-astra"
[model_providers.isolated]
name="isolated"
base_url="http://127.0.0.1:$(cat "$root/port")/v1"
wire_api="responses"
[projects."$HOME"]
trust_level="trusted"
[tui]
status_line=["model-with-reasoning","context-used","current-dir","thread-title"]
EOF
app config check
width=120
if [[ $2 == cursor ]]; then width=237; fi
if [[ $2 == legacy ]]; then width=218; fi
outer new-session -d -x "$width" -y 60 -c "$root" "$lib/launcher; exec bash --norc"
for i in {1..80}; do
    if app pane list >"$root/list" 2>/dev/null; then break; fi
    sleep .1
done
id=$(python3 -c 'import json,sys; p=json.load(sys.stdin)["result"]["panes"][0]; assert p["cwd"]==sys.argv[1]; print(p["pane_id"])' "$root" <"$root/list")
sleep .5
app pane process-info --pane "$id" | grep -q bash
# Dismiss the first-run onboarding and optional integrations dialog.
sleep .6
outer send-keys Enter
sleep .2
outer send-keys Escape
sleep .3
if [[ $2 == cut-line || $2 == cut-line-claude ]]; then
    outer send-keys -l 'bash-left bash-right'
    sleep .3
    outer capture-pane -p | grep -F 'bash-left bash-right'
    outer send-keys Left Left Left F2
    sleep .3
    if outer capture-pane -p | grep -Eq 'bash-left|bash-right'; then exit 1; fi
    echo 'Bash: F2 cleared both sides of the cursor'
fi
if [[ $2 == legacy ]]; then
    # Simulate the original TERM_PROGRAM of a process started before the fix.
    echo codex > "$root/start"
else
    if [[ $2 == stop-claude || $2 == from-claude || $2 == cut-line-claude ]]; then
        cp scripts/brigada/claude.bash "$root/start"
    else
        cp scripts/brigada/codex.bash "$root/start"
    fi
fi
app pane run "$id" "exec env -u TMUX -u TMUX_PANE TERM_PROGRAM=herdr /usr/bin/bash --rcfile $root/start -i"
sleep 3
if outer capture-pane -p|grep -q "esc close"; then outer send-keys Escape; sleep .4; fi
screen(){ outer capture-pane -p | cut -c27- | tail -15; }
wait_for(){
    for i in {1..120}; do
        if outer capture-pane -p | grep -F "$1" >/dev/null; then return; fi
        sleep .1
    done
    screen
    echo "Missing $1" >&2
    exit 1
}
if [[ $2 == stop-claude || $2 == from-claude || $2 == cut-line-claude ]]; then wait_for 'Claude Code'; else wait_for 'Context 0% used'; fi
if [[ $2 == cut-line || $2 == cut-line-claude ]]; then
    outer send-keys -l 'left-side right-side'
    wait_for 'left-side right-side'
    outer send-keys Left Left Left Left Left F2
    if [[ $2 == cut-line ]]; then
        wait_for '› Ask Codex'
        undo=C-z
    else
        wait_for 'ctrl+y to paste deleted text'
        undo=C-y
    fi
    if outer capture-pane -p | grep -Eq 'left-side|right-side|Working|Warnings ·'; then exit 1; fi
    outer send-keys "$undo"
    wait_for 'left-side right-side'
    echo "$2: F2 cleared both sides of the cursor and $undo restored the line"
    exit 0
fi
if [[ $2 == cursor ]]; then
    # Compare visible caret and prompt in one tmux command queue, counting from zero.
    check_prompt_cursor(){
        for _ in {1..60}; do
            outer display-message -p '#{cursor_y} #{cursor_flag}' \; capture-pane -p
            sleep .035
        done | python3 -c 'import sys
samples = []
for _ in range(60):
    y, visible = map(int, next(sys.stdin).split())
    rows = [next(sys.stdin) for _ in range(60)]
    prompt = max(i for i, row in enumerate(rows) if "› Ask Codex" in row)
    if visible:
        samples.append(y - prompt)
print(sys.argv[1], "visible", len(samples), "offsets", sorted(set(samples)))
assert samples and not any(samples)' "$1"
    }
    check_prompt_cursor idle
    outer send-keys -l hold-turn
    sleep .25
    outer send-keys Enter
    wait_for 'Working'
    check_prompt_cursor working
    outer send-keys Escape
    wait_for 'nterrupted'
    sleep .3
    check_prompt_cursor interrupted
    exit 0
fi
if [[ $2 == stop || $2 == stop-claude ]]; then
    outer send-keys -l hold-turn
    sleep .2
    outer send-keys Enter
    wait_for ' Stop'
    for i in {1..50}; do test ! -f "$root/held" || break; sleep .1; done
    test -f "$root/held"
    read -r col row < <(outer capture-pane -p | python3 -c 'import sys
for y,line in enumerate(sys.stdin,1):
    if " Stop" in line:
        print(line.index(" Stop")+2,y)
        break')
    outer send-keys -l "$(printf '\033[<0;%s;%sM\033[<0;%s;%sm' "$col" "$row" "$col" "$row")"
    if [[ $2 == stop-claude ]]; then
        # Claude restores a turn interrupted before its first token as a draft.
        for i in {1..50}; do
            if app pane get "$id" | jq -e '.result.pane.agent_status | IN("idle","done")' >/dev/null; then break; fi
            sleep .1
        done
        app pane get "$id" | jq -e '.result.pane.agent_status | IN("idle","done")' >/dev/null
        outer send-keys C-u
    else
        wait_for 'nterrupted'
    fi
    sleep .5
    if outer capture-pane -p | grep -q ' Stop'; then exit 1; fi
    outer send-keys -l continue-test
    sleep .2
    outer send-keys Enter
    wait_for 'Test ready.'
    test "$(app pane get "$id" | jq -r '.result.pane.terminal_id')" = "$(jq -r '.result.panes[0].terminal_id' "$root/list")"
    if [[ $2 == stop-claude ]]; then
        for i in {1..100}; do
            percent=$(cat "$HOME"/.cache/brigada/claude-context/* 2>/dev/null || :)
            if [[ $percent =~ ^[1-9][0-9]?$ ]] && outer capture-pane -p | cut -c1-24 | grep -q "$percent%"; then break; fi
            sleep .1
        done
        echo "Claude status percentage: $percent"
        [[ $percent =~ ^[1-9][0-9]?$ ]]
        outer capture-pane -p | cut -c1-24 | grep -F "$percent%"
    fi
    echo 'Stop interrupted the turn and the same terminal answered again'
    exit 0
fi
if [[ $2 == legacy ]]; then
    wait_for 'for shortcuts'
    screen | tail -1 | grep -q 'Context 0% used.*for shortcuts.*warning'
fi
if [[ $2 == claude-setup || $2 == claude || $2 == fresh || $2 == reuse || $2 == from-claude ]]; then
    # Use a second untouched tab as a witness. All pane IDs come from this server.
    echo 'Actualizat: test' >"$HOME/PROJECT_STATE.md"
    app tab create --no-focus --cwd "$root" >"$root/other"
    export HERDR_SESSION=brigada HERDR_PANE_ID=$id CODEX_THREAD_ID=test-id
    HERDR_TAB_ID=$(jq -r '.result.panes[0].tab_id' "$root/list")
    HERDR_WORKSPACE_ID=$(jq -r '.result.panes[0].workspace_id' "$root/list")
    export HERDR_TAB_ID HERDR_WORKSPACE_ID
    if [[ $2 == from-claude ]]; then
        unset CODEX_THREAD_ID
        export CLAUDE_CODE_SESSION_ID=test-id
        app pane report-agent-session "$id" --source herdr:claude --agent claude --agent-session-id test-id
        if CLAUDE_CODE_SESSION_ID=wrong app fresh --replace; then exit 1; fi
        if env -u CLAUDE_CODE_SESSION_ID CODEX_THREAD_ID=test-id "$lib/launcher" fresh --replace; then exit 1; fi
        outer send-keys -l continue-test
        sleep .2
        outer send-keys Enter
        wait_for 'Test ready.'
        sleep 1
        source_empty(){
            python3 -B -c 'import sys
sys.path.insert(0, sys.argv[1])
import fresh
sys.exit(not fresh.source_empty(fresh.pane(sys.argv[2])))' "$lib" "$id"
        }
        source_empty
        outer send-keys -l 'draft text'
        sleep .5
        if source_empty; then echo 'Draft not detected' >&2; exit 1; fi
        outer send-keys C-u
        sleep .5
        source_empty
        echo 'Claude draft detected and empty prompt accepted'
    else
        app pane report-agent-session "$id" --source herdr:codex --agent codex --agent-session-id test-id
        if CODEX_THREAD_ID=wrong app fresh --replace; then exit 1; fi
    fi
    app pane list | jq -e '.result.panes | length==2' >/dev/null
    args=()
    if [[ $2 == claude || $2 == claude-setup ]]; then args=(--agent claude); fi
    if [[ $2 == reuse ]]; then
        app tab create --no-focus --cwd "$root" --env BRIGADA_START_CODEX=1 >"$root/new"
        target=$(jq -r '.result.root_pane.pane_id' "$root/new")
        terminal=$(jq -r '.result.root_pane.terminal_id' "$root/new")
        for i in {1..80}; do
            if app pane read "$target" --source detection --format text --lines 12 | grep -q 'Context 0% used'; then break; fi
            sleep .2
        done
        app tab focus "$(jq -r '.result.root_pane.tab_id' "$root/new")"
        sleep .6
        args=(--reuse "$target" "$terminal")
    fi
    if [[ $2 == claude-setup ]]; then
        app fresh --replace "${args[@]}" >"$root/transfer" &
        transfer_pid=$!
        wait_for 'Choose the text style'
        app pane get "$id" | jq -e '.result.pane.focused == false' >/dev/null
        outer send-keys Enter
        wait_for 'Security notes'
        outer send-keys Enter
        wait_for 'Trust this folder?'
        sleep 1
        app pane get "$id" | jq -e '.result.pane.focused == false' >/dev/null
        # The fixture runs in a disposable HOME with no credentials.
        outer send-keys Down
        wait_for '❯ Yes, I trust this folder'
        sleep .4
        outer send-keys Enter
        wait_for 'Claude Code'
        for i in {1..100}; do test ! -s "$root/transfer" || break; sleep .1; done
        test -s "$root/transfer" || { outer capture-pane -p | sed '/^ *$/d'; exit 1; }
        wait "$transfer_pid"
    else
        app fresh --replace "${args[@]}" >"$root/transfer"
    fi
    if [[ $2 == fresh ]]; then
        # The new tab was confirmed empty. Text arriving there before source
        # completion must survive the handoff, without keeping the old tab.
        target=$(jq -r '.ready' "$root/transfer")
        app pane send-text "$target" 'destination-draft' >/dev/null
    fi
    for i in {1..50}; do
        if grep -q retained "$XDG_STATE_HOME"/brigada/*.fresh 2>/dev/null; then
            cat "$XDG_STATE_HOME"/brigada/*.fresh >&2
            exit 1
        fi
        if grep -q completed "$XDG_STATE_HOME"/brigada/*.fresh 2>/dev/null; then break; fi
        sleep .2
    done
    grep -q completed "$XDG_STATE_HOME"/brigada/*.fresh
    app pane list >"$root/after"
    python3 -IS - "$root" <<'PY'
import json, sys
from pathlib import Path
root = Path(sys.argv[1])
def read(name):
    return json.loads((root / name).read_text())
transfer = read("transfer")
other = read("other")["result"]["root_pane"]
panes = {p["pane_id"]:p for p in read("after")["result"]["panes"]}
assert set(panes) == {other["pane_id"], transfer["ready"]}
assert panes[other["pane_id"]]["terminal_id"] == other["terminal_id"]
assert transfer["replacing"] not in panes
new = panes[transfer["ready"]]
assert new["focused"] and new["agent"] == transfer["agent"] and new["cwd"] == str(root)
PY
    if [[ $2 == claude || $2 == claude-setup ]]; then
        jq -e '.agent == "claude"' "$root/transfer"
        wait_for 'Claude Code'
    else
        wait_for 'Context 0% used'
    fi
    if [[ $2 == fresh ]]; then
        wait_for '› destination-draft'
        echo 'Destination draft preserved'
    fi
    echo 'Replaced only the original conversation in the same project'
    exit 0
fi
outer send-keys C-v
wait_for '› [Image #1]'
sleep .5
screen | grep -B1 -F '› [Image #1]' | head -1 | grep -q '^──'
outer send-keys -l 'Test'
sleep .45
outer send-keys Enter
wait_for '› 1. alpha'
test -f "$root/asked"
echo 'Image received without thumbnail rows'
# The question overrides the working dot, including after expansion.
sleep .3
outer capture-pane -ep | grep -F '38;2;243;139;168m●' >/dev/null
screen | grep -Fq '2. bravo'
outer send-keys Down
wait_for '› 2. bravo'
outer send-keys Enter
wait_for '0 comprimări'
sleep .3
if outer capture-pane -ep | grep -F '38;2;243;139;168m●' >/dev/null; then exit 1; fi
wait_for 'Test ready.'
outer capture-pane -p | cut -c27- | sed '/^ *$/d' | grep -A1 -F 'Re: Test choice?' | grep bravo >/dev/null
echo 'Question opened and second option submitted'
# The isolated session has one tab named 1. Its status dot has its own style.
red_tab(){ outer capture-pane -ep | cut -d '│' -f1 | grep -F '38;2;243;139;168m1' >/dev/null; }
if red_tab; then echo 'Tab red before compaction' >&2; exit 1; fi
outer send-keys -l /compact
sleep .4
outer send-keys Enter
wait_for '1 comprimare'
if [[ $2 == legacy ]]; then
    screen | tail -1 | grep -q '1 comprimare.*for shortcuts.*warning'
fi
test "$(grep -ho '"type":"compacted"' "$root"/.codex/sessions/*/*/*/*.jsonl | wc -l)" = 1
red_tab
outer capture-pane -p | cut -d '│' -f1 | grep -Ei 'codex +×1' >/dev/null
echo 'One compaction recorded and displayed with a red tab name'
