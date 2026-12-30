#!/usr/bin/env bash
# Run from the checkout. Optional argument is a patched Nexus fzf picker.
set -euo pipefail
root=$(mktemp -d)
outer(){ tmux -L "${root##*/}" -f /dev/null "$@"; }
cleanup(){
    outer kill-server 2>/dev/null || :
    python3 -IS -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
trap cleanup EXIT
mkdir -p "$root"/{Projects/demo/.git,.config/herdr,.local/lib/brigada,bin}
cp scripts/brigada/{codex,claude}.bash "$root/.local/lib/brigada/"
echo '{"roots":["~/Projects"],"extra":{}}' >"$root/.config/herdr/projects.json"
install -m755 "${1:-scripts/brigada/brigada-project-shell}" "$root/bin/picker"
for agent in codex claude; do
    printf '#!/bin/bash\necho "%s $PWD" >> "$HOME/result"\n' "$agent" >"$root/bin/$agent"
    chmod +x "$root/bin/$agent"
done
echo 'PS1="shell-ready "' >"$root/.bashrc"
wait_for(){
    for _ in {1..100}; do
        if outer capture-pane -pt "$name" | grep -q "$1"; then return; fi
        sleep .05
    done
    outer capture-pane -pt "$name"
    exit 1
}
pick_project(){
    if [[ $mode == fzf ]]; then
        wait_for '3/3'
        outer send-keys -t "$name" Down Enter
    else
        outer send-keys -t "$name" demo Enter
    fi
}
mode=portable
if [[ $# != 0 ]]; then mode=fzf; fi
for name in codex claude terminal direct; do
    start=''
    if [[ $name == direct ]]; then start=claude; fi
    outer new-session -d -s "$name" -c "$root" -x 100 -y 25 \
        "exec env -i HOME=$root HERDR_ENV=1 HERDR_SESSION=brigada BRIGADA_START_AGENT=$start LANG=C.UTF-8 TERM=xterm-256color PATH=$root/bin:/usr/bin:/bin $root/bin/picker"
    if [[ $name != direct ]]; then
        wait_for 'Proiect sau folder'
        pick_project
        wait_for 'Claude Code'
        if [[ $name == codex ]]; then
            if [[ $# == 0 ]]; then outer send-keys -t "$name" 0 Enter
            else outer send-keys -t "$name" Escape; fi
            wait_for 'Proiect sau folder'
            pick_project
            wait_for 'Claude Code'
        fi
        if [[ $mode == fzf ]]; then
            case "$name" in
                claude) outer send-keys -t "$name" Down ;;
                terminal) outer send-keys -t "$name" Down Down ;;
            esac
            outer send-keys -t "$name" Enter
        else
            case "$name" in
            codex) outer send-keys -t "$name" Enter ;;
            claude) outer send-keys -t "$name" claude Enter ;;
            terminal) outer send-keys -t "$name" terminal Enter ;;
            esac
        fi
    fi
    wait_for shell-ready
    if [[ $name != direct ]]; then
        [[ $(outer display-message -pt "$name" '#{pane_current_path}') == "$root/Projects/demo" ]]
    fi
done
diff -u <(printf '%s\n' "codex $root/Projects/demo" "claude $root/Projects/demo" "claude $root") "$root/result"
echo 'Project selection, back, Codex, Claude, terminal and direct launch OK'
