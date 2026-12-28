#!/usr/bin/env bash
# Colle pour de vrai dans un champ de texte, sur un KWin virtuel à part : ni la session en cours ni sa copie ne bougent.
# « scripts/essai-collage.sh bepo » : la même chose sur un clavier Bépo.
# Il faut kwin_wayland, dbus-run-session et GTK 4 pour Python.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=$(cargo test --no-run --message-format=json 2>/dev/null | grep -o '"executable":"[^"]*"' | tail -1 | cut -d'"' -f4)
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
mkdir -m 700 "$d/run"
mkdir -p "$d/data/applications" "$d/config" "$d/cache"
printf '[Desktop Entry]\nType=Application\nName=Essai\nExec="%s"\nX-KDE-Wayland-Interfaces=org_kde_plasma_window_management,org_kde_kwin_fake_input\n' "$bin" > "$d/data/applications/essai.desktop"
printf '[Layout]\nUse=true\nLayoutList=fr\nVariantList=%s\n' "${1:-}" > "$d/config/kxkbrc"
cat > "$d/champ.py" <<'P'
import gi, sys
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib
def go(a):
    w = Gtk.ApplicationWindow(application=a, default_width=400)
    e = Gtk.Entry()
    e.connect("changed", lambda e: open(sys.argv[1], "w").write(e.get_text()))
    w.set_child(e); w.present(); e.grab_focus()
    GLib.timeout_add_seconds(20, a.quit)
a = Gtk.Application(application_id="fr.essai.champ")
a.connect("activate", go)
a.run()
P
cat > "$d/dedans.sh" <<P
python3 "$d/champ.py" "$d/lu" & sleep 3
LUCARNE_ESSAI_COLLAGE=normal "$bin" --ignored --exact sys::paste::tests::colle_pour_de_vrai 2>&1 | tail -8
P
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$d/run" XDG_DATA_HOME="$d/data" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
  timeout 40 dbus-run-session -- kwin_wayland --virtual --no-lockscreen --exit-with-session "bash $d/dedans.sh" 2> "$d/kwin.log" || true
if [ "$(cat "$d/lu" 2>/dev/null)" = "collé pour de vrai" ]; then echo "Collé."; else echo "Rien de collé : « $(cat "$d/lu" 2>/dev/null) »"; tail -15 "$d/kwin.log"; exit 1; fi
