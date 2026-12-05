#!/bin/sh
# Start everything in the Loma Hub container. The Hub program runs in front;
# the others are restarted if they stop.
set -eu
D=${LOMA_DATA:-/data}
H=/opt/loma-hub
mkdir -p "$D/mosquitto" "$D/tailscale" "$D/node-red"

# the device login, made once
if [ ! -s "$D/mqtt-password" ]; then
  head -c 18 /dev/urandom | base64 | tr '+/' '-_' | tr -d '=\n' > "$D/mqtt-password"
  chmod 600 "$D/mqtt-password"
fi
rm -f "$D/mosquitto/passwd"
mosquitto_passwd -c -b "$D/mosquitto/passwd" loma "$(cat "$D/mqtt-password")"
chown -R mosquitto "$D/mosquitto"
chmod 700 "$D/mosquitto"
chmod 600 "$D/mosquitto/passwd"

# Loma's device flows: put in place on first start and when the Hub updates
if [ "$(cat "$D/node-red/.loma-version" 2>/dev/null || true)" != "$(cat "$H/VERSION")" ]; then
  cp "$H/node-red/flows.json" "$D/node-red/flows.json"
  cp "$H/VERSION" "$D/node-red/.loma-version"
fi
cp "$H/node-red/settings.js" "$D/node-red/settings.js"

keep() { # name, command…: run in the background, again whenever it stops
  name=$1; shift
  ( while true; do "$@" || true; echo "$name stopped; starting again in 3 s" >&2; sleep 3; done ) &
}
keep mosquitto mosquitto -c "$H/mosquitto.conf"
keep tailscaled tailscaled --tun=userspace-networking --statedir="$D/tailscale" --socket="$D/tailscale/sock"
keep node-red node-red --userDir "$D/node-red" --settings "$D/node-red/settings.js"

exec loma-hub
