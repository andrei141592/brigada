#!/usr/bin/env bash
# Run from the repository root with a release build and the bundled project picker.
set -euo pipefail
if [[ ${1:-} != isolated || -n ${HOME:-} ]]; then
    exec env -i PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=xterm-256color bash "$0" isolated "${BRIGADA_TEST_PICKER:-$PWD/scripts/brigada/brigada-project-shell}"
fi
root=$(mktemp -d /var/tmp/brigada-resume-XXXXXXXX)
export HOME=$root XDG_CONFIG_HOME=$root/.config XDG_STATE_HOME=$root/state XDG_RUNTIME_DIR=$root/runtime
export PATH="$root/bin:$PATH"
lib=$root/.local/lib/brigada
session=$XDG_CONFIG_HOME/herdr/sessions/brigada
outer(){ tmux -L "${root##*/}" -f /dev/null "$@"; }
cleanup(){
    outer kill-session 2>/dev/null || :
    "$lib/launcher" --confirm-stop session stop brigada >/dev/null 2>&1 || :
    python3 -IS -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
trap cleanup EXIT
mkdir -p "$lib" "$session" "$XDG_CONFIG_HOME/brigada" "$root/bin" "$root/project" "$XDG_RUNTIME_DIR"
cp scripts/brigada/{launcher,ui.py} "$lib/"
cp target/release/herdr "$lib/brigada"
install -m755 "$2" "$root/bin/brigada-project-shell"
echo '{"roots":[],"extra":{}}' >"$XDG_CONFIG_HOME/herdr/projects.json"
printf 'onboarding = false\n[experimental]\nallow_nested = true\n[terminal]\ndefault_shell = "%s/bin/brigada-project-shell"\n' "$root" >"$XDG_CONFIG_HOME/brigada/config.toml"
cat >"$root/bin/codex" <<'MOCK'
#!/bin/bash
printf '%s %s %s\n' "$PWD" "$1" "$2" >> "$HOME/resumed"
MOCK
chmod +x "$root/bin/codex"
id=01951234-1234-7123-8123-123456789abc
cat >"$session/session.json" <<JSON
{"version":3,"active":0,"selected":0,"workspaces":[{"id":"w1","identity_cwd":"$root/project","active_tab":0,"tabs":[
{"layout":{"Pane":1},"panes":{"1":{"cwd":"$root/project","agent_session":{"source":"herdr:codex","agent":"codex","kind":"id","value":"$id"}}},"focused":1,"root_pane":1,"zoomed":false},
{"layout":{"Pane":2},"panes":{"2":{"cwd":"$root/project"}},"focused":2,"root_pane":2,"zoomed":false}
]}]}
JSON
outer new-session -d -x 120 -y 50 -c "$root" "$lib/launcher; exec bash --norc"
for i in {1..100}; do
    if [[ -s $root/resumed ]] && "$lib/launcher" pane read w1:p2 2>/dev/null |grep -q 'Proiect sau folder'; then
        [[ $(cat "$root/resumed") == "$root/project resume $id" ]]
        echo 'Restored Codex once in the saved directory. Ordinary tab kept the picker.'
        exit 0
    fi
    sleep .1
done
"$lib/launcher" pane read w1:p1 | head -c 260 >&2
tail -12 "$session/herdr-server.log" >&2
"$lib/launcher" pane list >&2
exit 1
