#!/bin/sh
# Installe Lucarne pour l'utilisateur courant. « ./install.sh --remove » défait tout.
set -eu
bin="$HOME/.local/bin/lucarne"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps"
cfg="${XDG_CONFIG_HOME:-$HOME/.config}"
if [ "${1:-}" = "--remove" ]; then
  [ -x "$bin" ] && { "$bin" quit 2>/dev/null || true; sleep 1; "$bin" kde 2>/dev/null || true; "$bin" hotkey restore 2>/dev/null || true; "$bin" files --rendre 2>/dev/null || true; }
  rm -f "$bin" "$icons/lucarne.svg" "$apps"/lucarne.desktop "$apps"/lucarne-files.desktop "$apps"/lucarne-tasks.desktop "$apps"/lucarne-notes.desktop "$apps"/lucarne-calc.desktop "$apps"/lucarne-photos.desktop "$apps"/lucarne-settings.desktop "$cfg/autostart/lucarne.desktop"
  echo "Lucarne est retirée. Tes notes et réglages sont conservés."
  exit 0
fi
cd "$(dirname "$0")"
cargo build --release
mkdir -p "$HOME/.local/bin" "$apps" "$icons"
install -m755 target/release/lucarne "$bin"
install -m644 assets/lucarne.svg "$icons/lucarne.svg"
entry() { # fichier nom commentaire arguments catégories
  printf '[Desktop Entry]\nType=Application\nName=%s\nComment=%s\nExec="%s" %s\nIcon=lucarne\nCategories=%s\nTerminal=false\nX-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2\nX-KDE-Wayland-Interfaces=org_kde_plasma_window_management\n' "$2" "$3" "$bin" "$4" "$5" > "$apps/$1.desktop"
}
entry lucarne "Lucarne" "Barre et recherche" "" "Utility;"
entry lucarne-files "Fichiers (Lucarne)" "Explorateur à onglets" "files %f" "System;FileManager;"
echo "MimeType=inode/directory;" >> "$apps/lucarne-files.desktop"
entry lucarne-tasks "Moniteur (Lucarne)" "Processus et performances" "tasks" "System;Monitor;"
entry lucarne-notes "Notes (Lucarne)" "Bloc-notes à onglets" "notes %f" "Utility;TextEditor;"
entry lucarne-calc "Calculatrice (Lucarne)" "Calculs et conversions" "calc" "Utility;Calculator;"
entry lucarne-photos "Photos (Lucarne)" "Visionneuse d'images" "photos %f" "Graphics;Viewer;"
entry lucarne-settings "Réglages de Lucarne" "Barre, widgets, thème" "settings" "Settings;"
# KWin relit ses droits ici : sans cela, pas de miniatures avant la prochaine session.
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
echo "Installée. Lance « lucarne », puis Meta+Espace pour le guide (« lucarne hotkey » donne Alt+Espace à la recherche)."
