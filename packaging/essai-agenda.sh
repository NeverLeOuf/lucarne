#!/bin/sh
# Essaie la lecture et l'écriture d'un agenda contre un vrai serveur, jetable et local (Radicale, par uvx).
set -eu
d=$(mktemp -d)
trap 'kill $p 2>/dev/null || true; rm -rf "$d"' EXIT INT TERM
port=${PORT:-5239}
echo 'essai:secret' > "$d/users"
mkdir -p "$d/f"
uvx --quiet radicale --server-hosts "127.0.0.1:$port" --auth-type htpasswd --auth-htpasswd-filename "$d/users" \
  --auth-htpasswd-encryption plain --storage-filesystem-folder "$d/f" --logging-level error &
p=$!
u="http://127.0.0.1:$port"
i=0
until curl -s -o /dev/null "$u/"; do i=$((i + 1)); [ $i -lt 150 ] || exit 1; sleep 0.2; done
curl -sf -u essai:secret -X MKCALENDAR "$u/essai/perso/" --data '<?xml version="1.0"?><C:mkcalendar xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><set><prop><displayname>Perso</displayname><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set></prop></set></C:mkcalendar>'
LUCARNE_AGENDA="$u/" "$@"
