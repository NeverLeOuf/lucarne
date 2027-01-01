#!/bin/sh
# Essaie le presse-papiers sous un bureau Wayland jetable et sans écran (Sway, sinon KWin) : le tien n'est pas touché.
# Exemple : packaging/essai-copie.sh cargo test
set -eu
if [ -z "${LUCARNE_COPIE:-}" ]; then LUCARNE_COPIE=1 exec dbus-run-session -- "$0" "$@"; fi
d=$(mktemp -d)
p=
trap 'kill $p 2>/dev/null || true; rm -rf "$d"' EXIT INT TERM
chmod 700 "$d"
unset DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$d"
if command -v sway >/dev/null; then
  : > "$d/sway.conf"
  # Sway refuse de tourner en administrateur, ce que l'on est dans le conteneur de GitHub.
  sans=
  if [ "$(id -u)" = 0 ]; then
    chown -R 65534:65534 "$d"
    sans="setpriv --reuid=65534 --regid=65534 --clear-groups"
  fi
  WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman $sans sway -c "$d/sway.conf" 2>"$d/log" &
else
  XDG_CONFIG_HOME="$d" kwin_wayland --virtual --no-lockscreen --socket wayland-1 2>"$d/log" &
fi
p=$!
i=0
until s=$(find "$d" -name 'wayland-*' -type s | head -n 1) && [ -n "$s" ]; do
  i=$((i + 1))
  [ $i -lt 100 ] || { cat "$d/log"; exit 1; }
  sleep 0.1
done
export WAYLAND_DISPLAY="${s##*/}"
# Un seul presse-papiers : un essai après l'autre.
"$@" -- --ignored --exact --test-threads=1 sys::clip_wl::tests::un_code_ne_laisse_pas_de_trace \
  sys::clip_wl::tests::une_image_copiee_par_lucarne_ne_sannonce_pas 2>&1 | tee "$d/dit"
# Un test renommé ne passerait plus, mais ne raterait pas non plus.
grep -q '2 passed' "$d/dit"
