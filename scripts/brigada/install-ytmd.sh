#!/usr/bin/env bash
# Local Nexus build of YTMDesktop 2.1.0. Refuse to overwrite any existing install.
set -euo pipefail
name=youtube-music-desktop-app
dest=$HOME/.local/lib/$name
launcher=$HOME/.local/bin/$name
desktop=$HOME/.local/share/applications/$name.desktop
for file in "$dest" "$launcher" "$desktop"; do
    if [[ -e "$file" || -L "$file" ]]; then echo "Există deja $file" >&2; exit 1; fi
done
mkdir -p "$(dirname "$dest")" "$(dirname "$launcher")" "$(dirname "$desktop")"
work=$(mktemp -d)
trap 'python3 -IS -c "import shutil,sys;shutil.rmtree(sys.argv[1])" "$work"' EXIT
cd "$work"
curl -fsSL --retry 2 -o app.deb https://github.com/ytmdesktop/ytmdesktop/releases/download/v2.1.0/youtube-music-desktop-app_2.1.0_amd64.deb
echo 'db4040b1469ef214ed7438695f1dff62db3269cd908a6a6d04a71764c8bbe6d8  app.deb' | sha256sum -c
ar x app.deb
bsdtar -xf data.tar.*
npm install --ignore-scripts --no-fund --no-audit @electron/asar@4.0.1
archive=usr/lib/$name/resources/app.asar
node_modules/.bin/asar extract "$archive" extracted
python3 - <<'PY'
from pathlib import Path
p = Path("extracted/.vite/main/index.cjs")
s = p.read_text()
# Keep upstream authorization, use Unix HTTP alongside the native events socket.
for old, new in [
    ('host:this.listenIp,port:this.listenPort', 'path:this.getIpcPath()+".http"'),
    # Unix sockets lack an IP address. Keep the upstream limits per local client.
    ('global:!0,max:100,timeWindow:6e4', 'global:!0,max:100,timeWindow:6e4,keyGenerator:()=>"local"'),
    ('this.createMdnsServer()', 'void 0'),
    ('companionServerEnabled:!1', 'companionServerEnabled:!0'),
    ('companionServerCORSWildcardEnabled:!0', 'companionServerCORSWildcardEnabled:!1'),
    ('hideToTrayOnClose:!1', 'hideToTrayOnClose:!0'),
    # Restoring a paused page requires a gesture inside YTM before Companion can play.
    ('continueWhereYouLeftOff:!0', 'continueWhereYouLeftOff:!1'),
]:
    if s.count(old) != 1:
        raise SystemExit("Versiune YTMDesktop incompatibilă")
    s = s.replace(old, new)
p.write_text(s)
PY
node --check extracted/.vite/main/index.cjs
node_modules/.bin/asar pack extracted "$archive" --unpack '*.node'
cp "usr/share/pixmaps/$name.png" "usr/lib/$name/"
cp -a "usr/lib/$name" "$dest"
cat > "$launcher" <<'LAUNCH'
#!/usr/bin/env bash
set -eu
[[ -n ${XDG_RUNTIME_DIR:-} && -O $XDG_RUNTIME_DIR && $(stat -c %a "$XDG_RUNTIME_DIR") == 700 ]] || exit 1
umask 077
# After a crash the app leaves its sockets behind and then fails with EADDRINUSE.
# Remove only our own sockets that refuse connections, so nothing is listening.
/usr/bin/python3 -IS -c '
import os, socket, stat, sys
for name in ("ytmdesktop-ipc", "ytmdesktop-ipc.http"):
    path = os.path.join(sys.argv[1], name)
    try:
        info = os.lstat(path)
        if not stat.S_ISSOCK(info.st_mode) or info.st_uid != os.getuid():
            continue
        with socket.socket(socket.AF_UNIX) as peer:
            peer.settimeout(1)
            peer.connect(path)
    except ConnectionRefusedError:
        if os.path.samestat(info, os.lstat(path)):
            os.unlink(path)
    except OSError:
        pass
' "$XDG_RUNTIME_DIR" || true
exec "$HOME/.local/lib/youtube-music-desktop-app/youtube-music-desktop-app" --password-store=gnome-libsecret "$@"
LAUNCH
chmod 755 "$launcher"
sed -e "s|^Exec=.*|Exec=$launcher|" -e "s|^Icon=.*|Icon=$dest/$name.png|" -e '/^MimeType=/d' "usr/share/applications/$name.desktop" > "$desktop"
desktop-file-validate "$desktop"
