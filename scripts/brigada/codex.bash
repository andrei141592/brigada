# The Brigada project picker launches this rcfile in an interactive shell.
if [[ -r ~/.bashrc ]]; then
    source ~/.bashrc
fi
# Codex probes Herdr for Kitty images. Foot cannot paint the reserved rows.
TERM_PROGRAM=brigada codex
