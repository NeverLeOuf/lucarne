#!/bin/sh
# Harmonise Plasma, KWin, Dolphin et GTK avec Lucarne (sombre Encre, Inter, flou).
# « ./packaging/bureau.sh appliquer » pose le socle. « ./packaging/bureau.sh revenir » remet l'état d'avant.
# La première application garde une copie : les suivantes ne l'écrasent pas.
set -eu

ici=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
cfg="${XDG_CONFIG_HOME:-$HOME/.config}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
avant="$data/lucarne/bureau-avant"
police_dir="$data/fonts/lucarne"
schema_dir="$data/color-schemes"
fonte="$cfg/fontconfig/conf.d"
menus="$data/kio/servicemenus"

besoin() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "Il manque « $1 »." >&2
    exit 1
  }
}

dit() { printf '%s\n' "$*"; }

# Copie un fichier s'il existe, sinon note son absence pour pouvoir le retirer au retour.
garder() {
  src=$1
  nom=$2
  if [ -e "$src" ]; then
    cp -a "$src" "$avant/$nom"
  else
    : > "$avant/absent-$nom"
  fi
}

rendre() {
  src=$1
  nom=$2
  if [ -e "$avant/$nom" ]; then
    mkdir -p "$(dirname "$src")"
    cp -a "$avant/$nom" "$src"
  elif [ -e "$avant/absent-$nom" ]; then
    rm -f "$src"
  fi
}

sauver() {
  [ -d "$avant" ] && [ -f "$avant/MANIFEST" ] && return 0
  mkdir -p "$avant"
  garder "$cfg/kdeglobals" kdeglobals
  garder "$cfg/kwinrc" kwinrc
  garder "$cfg/plasmarc" plasmarc
  garder "$cfg/dolphinrc" dolphinrc
  garder "$cfg/gtk-3.0/settings.ini" gtk3.ini
  garder "$cfg/gtk-4.0/settings.ini" gtk4.ini
  garder "$cfg/kcminputrc" kcminputrc
  garder "$fonte/99-lucarne-inter.conf" font-inter.conf
  garder "$schema_dir/Encre.colors" Encre.colors
  garder "$menus/lucarne-main.desktop" lucarne-main.desktop
  if [ -d "$police_dir" ]; then
    cp -a "$police_dir" "$avant/fonts-lucarne"
  else
    : > "$avant/absent-fonts-lucarne"
  fi
  printf 'sauvé %s\n' "$(date -Iseconds)" > "$avant/MANIFEST"
}

poser_gtk() {
  fichier=$1
  mkdir -p "$(dirname "$fichier")"
  if [ ! -f "$fichier" ]; then
    printf '[Settings]\n' > "$fichier"
  fi
  # Remplace une clé, ou l'ajoute sous [Settings].
  python3 - "$fichier" "$2" "$3" <<'PY'
import pathlib, sys
p, key, val = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
text = p.read_text() if p.exists() else "[Settings]\n"
lines = text.splitlines()
out, done, in_settings = [], False, False
for line in lines:
    if line.strip() == "[Settings]":
        in_settings = True
        out.append(line)
        continue
    if line.startswith("[") and line.strip() != "[Settings]":
        if in_settings and not done:
            out.append(f"{key}={val}")
            done = True
        in_settings = False
    if in_settings and line.split("=", 1)[0] == key:
        out.append(f"{key}={val}")
        done = True
        continue
    out.append(line)
if not done:
    if "[Settings]" not in text:
        out.insert(0, "[Settings]")
    out.append(f"{key}={val}")
p.write_text("\n".join(out) + "\n")
PY
}

recharger() {
  command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
  if command -v qdbus6 >/dev/null; then
    qdbus6 org.kde.KWin /KWin reconfigure >/dev/null 2>&1 || true
  elif command -v qdbus >/dev/null; then
    qdbus org.kde.KWin /KWin reconfigure >/dev/null 2>&1 || true
  fi
  # Plasma relit les couleurs et la police.
  if command -v qdbus6 >/dev/null; then
    qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.refreshCurrentShell >/dev/null 2>&1 || true
  fi
  command -v dbus-send >/dev/null && dbus-send --session --type=signal /KGlobalSettings org.kde.KGlobalSettings.notifyChange int32:0 int32:0 >/dev/null 2>&1 || true
}

appliquer() {
  besoin kwriteconfig6
  besoin python3
  sauver
  mkdir -p "$police_dir" "$schema_dir" "$fonte"
  install -m644 "$ici/../assets/InterVariable.ttf" "$police_dir/InterVariable.ttf"
  install -m644 "$ici/../assets/Inter-LICENSE.txt" "$police_dir/Inter-LICENSE.txt"
  install -m644 "$ici/bureau/99-lucarne-inter.conf" "$fonte/99-lucarne-inter.conf"
  install -m644 "$ici/bureau/Encre.colors" "$schema_dir/Encre.colors"
  mkdir -p "$menus"
  install -m755 "$ici/bureau/lucarne-main.desktop" "$menus/lucarne-main.desktop"
  command -v fc-cache >/dev/null && fc-cache -f "$police_dir" >/dev/null

  # Breeze sombre d'abord : décorations, thème Plasma, icônes. Puis Encre par-dessus.
  if command -v lookandfeeltool >/dev/null; then
    lookandfeeltool -a org.kde.breezedark.desktop >/dev/null 2>&1 || true
  fi
  if command -v plasma-apply-desktoptheme >/dev/null; then
    plasma-apply-desktoptheme breeze-dark >/dev/null 2>&1 || true
  fi
  if command -v plasma-apply-colorscheme >/dev/null; then
    plasma-apply-colorscheme Encre >/dev/null 2>&1 || true
  fi

  kwriteconfig6 --file kdeglobals --group KDE --key AutomaticLookAndFeel --type bool false
  kwriteconfig6 --file kdeglobals --group KDE --key LookAndFeelPackage org.kde.breezedark.desktop
  kwriteconfig6 --file kdeglobals --group General --key ColorScheme Encre
  kwriteconfig6 --file kdeglobals --group General --key font "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
  kwriteconfig6 --file kdeglobals --group General --key menuFont "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
  kwriteconfig6 --file kdeglobals --group General --key toolBarFont "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
  kwriteconfig6 --file kdeglobals --group General --key smallestReadableFont "Inter,8,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
  kwriteconfig6 --file kdeglobals --group WM --key activeFont "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
  kwriteconfig6 --file kdeglobals --group Icons --key Theme breeze-dark
  kwriteconfig6 --file plasmarc --group Theme --key name breeze-dark
  kwriteconfig6 --file kwinrc --group Plugins --key blurEnabled --type bool true
  kwriteconfig6 --file kwinrc --group org.kde.kdecoration2 --key library org.kde.breeze
  kwriteconfig6 --file kwinrc --group org.kde.kdecoration2 --key theme Breeze

  poser_gtk "$cfg/gtk-3.0/settings.ini" gtk-application-prefer-dark-theme true
  poser_gtk "$cfg/gtk-3.0/settings.ini" gtk-font-name "Inter,  10"
  poser_gtk "$cfg/gtk-3.0/settings.ini" gtk-theme-name Breeze-Dark
  poser_gtk "$cfg/gtk-4.0/settings.ini" gtk-application-prefer-dark-theme true
  poser_gtk "$cfg/gtk-4.0/settings.ini" gtk-font-name "Inter,  10"
  poser_gtk "$cfg/gtk-4.0/settings.ini" gtk-theme-name Breeze-Dark

  recharger
  dit "Socle Encre posé. Pour tout remettre : ./packaging/bureau.sh revenir"
}

revenir() {
  [ -f "$avant/MANIFEST" ] || {
    echo "Aucune copie d'avant. Rien à remettre." >&2
    exit 1
  }
  # lookandfeeltool réécrit kdeglobals : on l'appelle d'abord, puis on repose les fichiers sauvés.
  if [ -f "$avant/kdeglobals" ]; then
    laf=$(kreadconfig6 --file "$avant/kdeglobals" --group KDE --key LookAndFeelPackage 2>/dev/null || true)
    if [ -n "$laf" ] && command -v lookandfeeltool >/dev/null; then
      lookandfeeltool -a "$laf" >/dev/null 2>&1 || true
    fi
    scheme=$(kreadconfig6 --file "$avant/kdeglobals" --group General --key ColorScheme 2>/dev/null || true)
    if [ -n "$scheme" ] && command -v plasma-apply-colorscheme >/dev/null; then
      plasma-apply-colorscheme "$scheme" >/dev/null 2>&1 || true
    fi
  fi
  rendre "$cfg/kdeglobals" kdeglobals
  rendre "$cfg/kwinrc" kwinrc
  rendre "$cfg/plasmarc" plasmarc
  rendre "$cfg/dolphinrc" dolphinrc
  rendre "$cfg/gtk-3.0/settings.ini" gtk3.ini
  rendre "$cfg/gtk-4.0/settings.ini" gtk4.ini
  rendre "$cfg/kcminputrc" kcminputrc
  rendre "$fonte/99-lucarne-inter.conf" font-inter.conf
  rendre "$schema_dir/Encre.colors" Encre.colors
  rendre "$menus/lucarne-main.desktop" lucarne-main.desktop
  if [ -d "$avant/fonts-lucarne" ]; then
    rm -rf "$police_dir"
    cp -a "$avant/fonts-lucarne" "$police_dir"
  elif [ -e "$avant/absent-fonts-lucarne" ]; then
    rm -rf "$police_dir"
  fi
  command -v fc-cache >/dev/null && fc-cache -f >/dev/null
  recharger
  dit "Bureau remis comme avant le socle."
}

case "${1:-}" in
  appliquer) appliquer ;;
  revenir) revenir ;;
  *)
    echo "Usage : $0 appliquer|revenir" >&2
    exit 1
    ;;
esac
