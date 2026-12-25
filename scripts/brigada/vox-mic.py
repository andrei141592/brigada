"""Read the route VoxCLI would select, without opening a recording stream."""
from pathlib import Path
import os
import subprocess
import sys

home = Path.home()
sys.path.insert(0, os.environ.get("BRIGADA_VOXCLI_DIR", str(home / "Projects/voxcli")))
import mic_route

prefs = mic_route.settings(home / ".local/share/dictare/history")
name = mic_route.resolve(prefs)
if name is None:
    print("Unavailable")
elif not name:
    info = subprocess.check_output(
        ["wpctl", "inspect", "@DEFAULT_AUDIO_SOURCE@"], text=True, timeout=1)
    print(next((s.split("=", 1)[1].strip(' "') for s in info.splitlines()
                if s.strip(" *").startswith("node.description =")), "System default"))
elif not prefs.get("fallback") and name not in mic_route.available():
    print("Unavailable")
else:
    key = "label" if name == prefs["name"] else "fallbackLabel"
    print(prefs.get(key) or "Selected input")
