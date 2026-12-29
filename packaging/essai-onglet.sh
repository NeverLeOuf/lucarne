#!/bin/sh
# Meta+Entrée jusqu'au bon onglet, pour de vrai : KWin sans écran, un bus et des dossiers à part, un profil vide.
# Ni le vrai navigateur, ni le vrai bureau ne sont touchés. Environ 30 secondes.
#   packaging/essai-onglet.sh <chromium ou un cousin> [dossier de l'extension Plasma Integration, décompressée]
set -eu
[ $# -ge 1 ] || { sed -n '2,4p' "$0"; exit 2; }
S=$(dirname "$(readlink -f "$0")")
D=$(mktemp -d /tmp/lucarne-onglet-XXXXXX)
trap 'rm -rf "$D"' EXIT
mkdir -p "$D/h" "$D/c/lucarne" "$D/d" "$D/s" "$D/k"
mkdir -m700 "$D/run"
echo '{"welcomed":true,"hints":false,"hide_taskbar":false,"notifications":true}' > "$D/c/lucarne/config.json"
env -i PATH="$PATH" LANG=fr_FR.UTF-8 S="$S/essai-onglet" D="$D" EXT="${2:-}" HEL="$1" \
    LUC="${LUCARNE:-$S/../target/debug/lucarne}" HOME="$D/h" XDG_CONFIG_HOME="$D/c" XDG_DATA_HOME="$D/d" \
    XDG_STATE_HOME="$D/s" XDG_CACHE_HOME="$D/k" XDG_RUNTIME_DIR="$D/run" XDG_CURRENT_DESKTOP=KDE \
    XDG_SESSION_TYPE=wayland XDG_DATA_DIRS=/usr/share \
    timeout 90 dbus-run-session -- kwin_wayland --virtual --width 1600 --height 900 --no-lockscreen \
    --no-global-shortcuts --socket wl-essai --exit-with-session \
    "sh -c 'node $S/essai-onglet/essai.mjs > $D/essai.log 2>&1'" > "$D/kwin.log" 2>&1 || true
cat "$D/essai.log"
grep -q "tout est bon" "$D/essai.log"
