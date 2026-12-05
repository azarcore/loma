#!/bin/sh
# Start everything in the Loma Hub container. The Hub program runs in front;
# the others are restarted if they stop.
set -eu
D=${LOMA_DATA:-/data}
H=/opt/loma-hub
mkdir -p "$D/mosquitto" "$D/tailscale" "$D/node-red"

# the device login and the internal login, made once
new_password() { head -c 18 /dev/urandom | base64 | tr '+/' '-_' | tr -d '=\n'; }
for f in mqtt-password mqtt-internal-password; do
  if [ ! -s "$D/$f" ]; then
    new_password > "$D/$f"
    chmod 600 "$D/$f"
  fi
done
rm -f "$D/mosquitto/passwd"
mosquitto_passwd -c -b "$D/mosquitto/passwd" loma "$(cat "$D/mqtt-password")"
mosquitto_passwd -b "$D/mosquitto/passwd" loma-internal "$(cat "$D/mqtt-internal-password")"
chown -R mosquitto "$D/mosquitto"
chmod 700 "$D/mosquitto"
chmod 600 "$D/mosquitto/passwd"

# Loma's device flows: put in place on first start and when the Hub updates
if [ "$(cat "$D/node-red/.loma-version" 2>/dev/null || true)" != "$(cat "$H/VERSION")" ]; then
  cp "$H/node-red/flows.json" "$D/node-red/flows.json"
  cp "$H/VERSION" "$D/node-red/.loma-version"
fi
cp "$H/node-red/settings.js" "$D/node-red/settings.js"
# Node-RED's broker login (its credentials file; not encrypted: nobody can open Node-RED)
printf '{"loma-broker":{"user":"loma-internal","password":"%s"}}\n' "$(cat "$D/mqtt-internal-password")" \
  > "$D/node-red/flows_cred.json"
chmod 600 "$D/node-red/flows_cred.json"

keep() { # name, command…: run in the background, again whenever it stops
  name=$1; shift
  ( while true; do "$@" || true; echo "$name stopped; starting again in 3 s" >&2; sleep 3; done ) &
}
keep mosquitto mosquitto -c "$H/mosquitto.conf"
keep tailscaled tailscaled --tun=userspace-networking --statedir="$D/tailscale" --socket="$D/tailscale/sock"
keep node-red node-red --userDir "$D/node-red" --settings "$D/node-red/settings.js"

LOMA_MQTT_USER=loma-internal LOMA_MQTT_PASSWORD_FILE="$D/mqtt-internal-password" \
  LOMA_DEVICE_PASSWORD_FILE="$D/mqtt-password" exec loma-hub
