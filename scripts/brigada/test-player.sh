#!/usr/bin/env bash
# Real TUI + private D-Bus. Never use the desktop bus or start a music stream.
set -euo pipefail
if [[ ${1:-} != isolated || -n ${HOME:-} ]]; then
    exec env -i PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=xterm-256color HERDR_ENV=1 dbus-run-session -- bash "$0" isolated
fi
root=$(mktemp -d /var/tmp/brigada-player-XXXXXXXX)
name=${root##*/}
export HOME=$root XDG_CONFIG_HOME=$root/config XDG_STATE_HOME=$root/state XDG_RUNTIME_DIR=$root/runtime
lib=$HOME/.local/lib/brigada
mkdir -p "$lib" "$HOME/.config/brigada" "$root/Music" "$XDG_RUNTIME_DIR"
if [[ -f ../omarchy-winamp/engine/plugin.py ]]; then
    mkdir -p "$HOME/.local/lib/winamp"
    cp ../omarchy-winamp/engine/*.py "$HOME/.local/lib/winamp/"
    ln -s ../winamp/plugin.py "$lib/player-plugin.py"
    chmod 700 "$XDG_RUNTIME_DIR"
fi
cp scripts/brigada/{launcher,ui.py} "$lib/"
cp target/release/herdr "$lib/brigada"
printf '[experimental]\nallow_nested = true\n[terminal]\ndefault_shell = "/bin/bash"\n' >"$HOME/.config/brigada/config.toml"
outer(){ tmux -L "$name" -f /dev/null "$@"; }
app(){ "$lib/launcher" "$@"; }
cleanup(){
    app --confirm-stop session stop brigada >/dev/null 2>&1 || :
    app session delete brigada >/dev/null 2>&1 || :
    outer kill-session 2>/dev/null || :
    python3 -IS -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
trap cleanup EXIT
wait_for(){
    for _ in {1..60};do
        if outer capture-pane -p |grep -F "$1" >/dev/null; then return; fi
        sleep .1
    done
    outer capture-pane -p |head -6
    echo "Missing $1" >&2
    exit 1
}
click(){
    outer send-keys -l "$(printf '\033[<0;%s;1M\033[<0;%s;1m' "$1" "$1")"
    sleep .25
}
outer new-session -d -x 120 -y 35 -c "$root" "$lib/launcher; exec bash --norc"
sleep 1.4
outer send-keys Enter
sleep .3
outer send-keys Escape
wait_for 'Deschide YouTube Music'
before=$(app pane list |jq -c '[.result.panes[].terminal_id]')
# No network, credentials or user data. Exercise the embedded adapter as shipped.
mkdir -p "$lib/search/bin"
cat > "$lib/search/bin/python" <<'SEARCH'
#!/bin/sh
test "$(cat)" = "Test" || exit 1
echo '[["aaaaaaaaaaa","Melodie demo","Artist demo"]]'
SEARCH
chmod +x "$lib/search/bin/python"
outer resize-window -x 190 -y 35
wait_for 'Listele mele'
button(){
    local col
    col=$(outer capture-pane -p | python3 -c 'import sys;print(sys.stdin.readline().index(sys.argv[1])+1)' "$1")
    click "$col"
}
button 'Caută'
wait_for 'Melodie sau artist'
outer send-keys -l Test
outer send-keys Enter
wait_for 'Melodie demo'
outer send-keys Enter
wait_for 'Adaugă în listă'
outer send-keys Down Enter
wait_for 'Listă nouă'
outer send-keys End Enter
wait_for 'Numele listei'
outer send-keys -l 'Test privat'
outer send-keys Enter
wait_for 'Test privat · 1'
outer capture-pane -p | head -10
outer send-keys Escape
wait_for 'Listele mele'
button 'Listele mele'
wait_for 'Test privat · 1'
outer send-keys Escape
outer resize-window -x 120 -y 35
wait_for 'Deschide YouTube Music'
echo 'Search and private playlist persistence OK'
x=$(outer capture-pane -p|python3 -c 'import sys;print(sys.stdin.readline().index("♫")+1)')
click "$x"
wait_for 'Radio'
outer send-keys Right Enter
wait_for 'Meditative'
outer send-keys Enter
wait_for 'URL HTTPS'
outer send-keys Escape
wait_for 'Deschide YouTube Music'
touch "$root/Music/Fixture.flac"
click "$x"
outer send-keys Right Right Enter
wait_for 'Director, piesă'
outer send-keys -l '~/Music'
outer send-keys Enter
wait_for 'Fixture'
outer capture-pane -p | head -1
click "$((x-3))"
wait_for 'Local · Fixture'
outer send-keys -l 'echo back-in-shell >worked'
outer send-keys Enter
sleep .4
grep -q back-in-shell "$root/worked"
click "$((x-3))"
for w in 100 65 64 42 32 16 120;do
    outer resize-window -x "$w" -y 35
    sleep .4
    wait_for 'Local'
    outer capture-pane -p | python3 -c 'import sys
lines = sys.stdin.read().splitlines()
row = next(i for i, line in enumerate(lines[:2]) if "Local" in line)
start = lines[row].find("│") + 1
assert not lines[row+1][start:].strip(), lines[:4]
print(lines[row])'
done
test "$before" = "$(app pane list |jq -c '[.result.panes[].terminal_id]')"
echo 'Player menu, radio, local, focus, folding, resizing OK'
