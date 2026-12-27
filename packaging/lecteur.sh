#!/bin/sh
# Fabrique le lecteur d'images que l'AppImage emporte : Tesseract d'un seul bloc, avec le français et l'anglais.
# Sources et langues viennent des dépôts signés d'Ubuntu. Lucarne lui donne ses images par un tube, en PGM :
# il n'a besoin d'aucune bibliothèque d'images. À lancer en root dans ce système : ./packaging/lecteur.sh [dossier de sortie]
set -eu
mkdir -p "${1:-target/lecteur}"
out="$(cd "${1:-target/lecteur}" && pwd)"
[ -x "$out/tesseract" ] && [ -f "$out/tessdata/fra.traineddata" ] && exit 0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
chmod 755 "$tmp"
if [ -f /etc/apt/sources.list.d/ubuntu.sources ]; then
  sed 's/^Types: .*/Types: deb-src/' /etc/apt/sources.list.d/ubuntu.sources > /etc/apt/sources.list.d/lecteur.sources
else
  sed -n 's/^deb /deb-src /p' /etc/apt/sources.list > /etc/apt/sources.list.d/lecteur.list
fi
apt-get update
apt-get install -y --no-install-recommends dpkg-dev g++ make autoconf automake libtool autoconf-archive pkg-config tesseract-ocr-fra tesseract-ocr-eng
cd "$tmp"
apt-get -o APT::Sandbox::User=root source leptonlib tesseract
export CFLAGS="-O2" CXXFLAGS="-O2"
cd "$tmp"/leptonlib-*/
autoreconf -fi
./configure --prefix="$tmp/base" --disable-shared --disable-programs --without-zlib --without-libpng --without-jpeg --without-giflib --without-libtiff --without-libwebp --without-libwebpmux --without-libopenjpeg
make -j"$(nproc)" install
cd "$tmp"/tesseract-*/
autoreconf -fi
PKG_CONFIG_PATH="$tmp/base/lib/pkgconfig" ./configure --prefix="$tmp/base" --disable-shared --disable-graphics --disable-legacy --disable-openmp --disable-doc --without-archive --without-curl LDFLAGS="-static-libstdc++ -static-libgcc"
make -j"$(nproc)" install
data="$(dirname "$(find /usr/share/tesseract-ocr -name fra.traineddata | head -1)")"
mkdir -p "$out/tessdata"
cp "$data/fra.traineddata" "$data/eng.traineddata" "$out/tessdata/"
cp /usr/share/doc/tesseract-ocr-fra/copyright "$out/tesseract-LICENSE.txt"
strip -o "$out/tesseract" "$tmp/base/bin/tesseract"
"$out/tesseract" --version
