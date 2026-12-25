#!/usr/bin/env bash
# Private metadata lookup helper. No browser profile or account credentials.
set -euo pipefail
dir="$HOME/.local/lib/brigada/search"
if [[ -e "$dir" || -L "$dir" ]]; then
    echo "Există deja $dir" >&2
    exit 1
fi
uv venv --python /usr/bin/python3 "$dir"
uv pip install --python "$dir/bin/python" ytmusicapi==1.12.5
