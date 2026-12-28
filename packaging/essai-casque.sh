#!/bin/sh
# Essaie la connexion d'un casque sans matériel : faux BlueZ (python3-dbusmock) sur un bus à part, vrai PipeWire sans carte son.
# Rien ne touche au Bluetooth ni au son de la session. Paquets : python3-dbusmock dbus pipewire pipewire-pulse wireplumber pulseaudio-utils.
set -eu
cd "$(dirname "$0")/.."
exe=$(cargo test --no-run --message-format=json 2>/dev/null | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -1)
t=$(mktemp -d); chmod 700 "$t"
export HOME="$t" XDG_RUNTIME_DIR="$t" XDG_CONFIG_HOME="$t/config" XDG_STATE_HOME="$t/state"
# WirePlumber sans son module Bluetooth, qui attendrait un vrai BlueZ.
mkdir -p "$t/config/wireplumber/wireplumber.conf.d"
echo 'wireplumber.profiles = { main = { hardware.bluetooth = disabled } }' >"$t/config/wireplumber/wireplumber.conf.d/sans-bluetooth.conf"
unset PULSE_SERVER WAYLAND_DISPLAY DISPLAY
exec dbus-run-session -- sh -eu -c '
  exe=$1
  export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
  trap "trap - TERM; kill \$(jobs -p) 2>/dev/null || true" EXIT
  "${PYTHON:-python3}" -m dbusmock --system --template bluez5 >/dev/null 2>&1 &
  pipewire >/dev/null 2>&1 & sleep 1
  wireplumber >/dev/null 2>&1 & pipewire-pulse >/dev/null 2>&1 & sleep 2
  sortie() { pactl load-module module-null-sink sink_name="$1" >/dev/null; }
  sortie pc; sortie tele; sleep 1; pactl set-default-sink pc
  mock() { m=$1; shift; gdbus call --system -d org.bluez -o /org/bluez -m org.bluez.Mock.$m "$@" >/dev/null; }
  dev=/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF
  prop() { gdbus call --system -d org.bluez -o $dev -m org.freedesktop.DBus.Mock.UpdateProperties org.bluez.Device1 "$1" >/dev/null; }
  mock AddAdapter hci0 essai
  mock AddDevice hci0 AA:BB:CC:DD:EE:FF "Mes écouteurs"
  prop "{\"Icon\": <\"audio-headset\">}"
  "$exe" casque_reel --ignored --nocapture & essai=$!
  sleep 3; echo "== le casque se connecte"
  prop "{\"Connected\": <true>}"
  sleep 1; echo "== sa sortie arrive"
  casque=$(pactl load-module module-null-sink sink_name=bluez_output.AA_BB_CC_DD_EE_FF.1)
  sleep 1; echo "== sa batterie arrive"
  gdbus call --system -d org.bluez -o $dev -m org.freedesktop.DBus.Mock.AddProperties org.bluez.Battery1 "{\"Percentage\": <byte 84>}" >/dev/null || true
  gdbus call --system -d org.bluez -o $dev -m org.freedesktop.DBus.Mock.EmitSignal org.freedesktop.DBus.Properties PropertiesChanged "sa{sv}as" "[<\"org.bluez.Battery1\">, <{\"Percentage\": <byte 84>}>, <@as []>]" >/dev/null
  sleep 3; echo "== il s en va"
  prop "{\"Connected\": <false>}"; pactl unload-module "$casque"
  wait $essai
' sh "$exe"
