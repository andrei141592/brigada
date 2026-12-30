#!/usr/bin/env bash
# Real install and attachment in a disposable HOME and tmux server.
set -euo pipefail
root=$(mktemp -d /var/tmp/brigada-setup-XXXXXXXX)
name=${root##*/}
repo=$(pwd)
app=$root/.local/bin/brigada
outer(){ tmux -L "$name" -f /dev/null "$@"; }
cleanup(){
    if [[ -x $app ]]; then "$app" --confirm-stop session stop brigada >/dev/null 2>&1 || :; fi
    outer kill-session 2>/dev/null || :
    python3 -IS -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$root"
}
if [[ ${1:-} == --build ]]; then
    export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
    export MISE_DATA_DIR=${MISE_DATA_DIR:-$HOME/.local/share/mise} MISE_CACHE_DIR=${MISE_CACHE_DIR:-$HOME/.cache/mise}
    export PATH="$CARGO_HOME/bin:$PATH"
fi
export HOME=$root XDG_CONFIG_HOME=$root/.config XDG_STATE_HOME=$root/state XDG_RUNTIME_DIR=$root/runtime
export XDG_DATA_HOME=$root/data XDG_CACHE_HOME=$root/cache
unset HERDR_SKIP_PICKER BRIGADA_START_AGENT BRIGADA_START_CODEX
unset CODEX_HOME HERDR_ENV HERDR_SESSION HERDR_CONFIG_PATH HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID HERDR_SOCKET_PATH HERDR_CLIENT_SOCKET_PATH BRIGADA_CONFIG_PATH BRIGADA_VOXCLI_DIR BRIGADA_SOURCE TMUX
trap cleanup EXIT
mkdir -p "$XDG_RUNTIME_DIR" "$root/repos/demo"
export BRIGADA_PROJECTS_DIR=$root/repos
if [[ ${1:-} == --build ]]; then
    scripts/brigada/manage.py install
else
    scripts/brigada/manage.py install --binary "$repo/target/release/herdr"
fi
export PATH="$HOME/.local/bin:/usr/bin:/bin"
"$app" doctor
outer new-session -d -x 120 -y 50 -c "$HOME" "$app"
for i in {1..100}; do
    if outer capture-pane -p |grep -q 'Proiect sau folder'; then break; fi
    sleep .1
done
outer capture-pane -p |grep -q 'Proiect sau folder'
outer send-keys demo Enter 3 Enter
for i in {1..60}; do
    if "$app" pane list | grep -q "$root/repos/demo"; then break; fi
    sleep .1
done
"$app" pane list | grep -q "$root/repos/demo"
"$app" reload-ui --status
echo 'Fresh installation, project picker and running client OK'
