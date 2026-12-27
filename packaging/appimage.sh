#!/bin/sh
# Emballe target/release/lucarne en AppImage : ./packaging/appimage.sh [dossier de sortie]
# Demande curl, zsync, et ./packaging/lecteur.sh lancé avant. À lancer sur un système ancien : l'AppImage ne marche pas avec une glibc plus vieille.
set -eu
cd "$(dirname "$0")/.."
out="$(mkdir -p "${1:-dist}" && cd "${1:-dist}" && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fetch() { # adresse empreinte fichier
  curl -fsSL --retry 3 -o "$tmp/$3" "$1"
  echo "$2  $tmp/$3" | sha256sum -c - >/dev/null
}
fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 tool
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d runtime
chmod +x "$tmp/tool"

dir="$tmp/Lucarne.AppDir"
install -Dm755 target/release/lucarne "$dir/usr/bin/lucarne"
install -Dm644 assets/lucarne.svg "$dir/lucarne.svg"
for f in assets/*-LICENSE.txt; do install -Dm644 "$f" "$dir/usr/share/licenses/lucarne/$(basename "$f")"; done
# Le lecteur de texte dans les images, fait par lecteur.sh.
install -Dm755 target/lecteur/tesseract "$dir/usr/bin/tesseract"
for f in target/lecteur/tessdata/*; do install -Dm644 "$f" "$dir/usr/share/tessdata/$(basename "$f")"; done
install -Dm644 target/lecteur/tesseract-LICENSE.txt "$dir/usr/share/licenses/lucarne/tesseract-LICENSE.txt"
ln -s usr/bin/lucarne "$dir/AppRun"
ln -s lucarne.svg "$dir/.DirIcon"
{
  printf '[Desktop Entry]\nType=Application\nName=Lucarne\nComment=Barre, recherche et outils de bureau\nExec=lucarne\nIcon=lucarne\nCategories=Utility;\nTerminal=false\nX-AppImage-Version=%s\nActions=files;tasks;notes;calc;photos;settings;\n' "$version"
  action() { printf '\n[Desktop Action %s]\nName=%s\nExec=lucarne %s\n' "$1" "$2" "$1"; }
  action files Fichiers; action tasks Moniteur; action notes Notes; action calc Calculatrice; action photos Photos; action settings Réglages
} > "$dir/lucarne.desktop"

# Les gestionnaires d'AppImage lisent cette ligne pour trouver les versions suivantes.
cd "$out"
ARCH=x86_64 "$tmp/tool" --appimage-extract-and-run --no-appstream --runtime-file "$tmp/runtime" \
  -u "gh-releases-zsync|NeverLeOuf|lucarne|latest|Lucarne-x86_64.AppImage.zsync" "$dir" Lucarne-x86_64.AppImage
