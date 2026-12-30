#!/bin/sh
# Build the Loma Hub image and check it end to end: the Hub starts, demo
# sensors report, pairing works, a Tasmota sensor is picked up, and a restart
# keeps keys and history. Cleans up after itself.
#
#   scripts/hub-smoke.sh            build, then check
#   scripts/hub-smoke.sh --no-build check the image already built
set -eu
cd "$(dirname "$0")/.."
IMAGE=loma-hub:dev
NAME=loma-hub-smoke-$$
VOLUME=$NAME-data
PORT=${HUB_SMOKE_PORT:-17811}
URL=http://localhost:$PORT

cleanup() {
  docker rm -f "$NAME" >/dev/null 2>&1 || true
  docker volume rm "$VOLUME" >/dev/null 2>&1 || true
}
trap cleanup EXIT
fail() { echo "hub smoke: FAILED: $*" >&2; docker logs --tail 40 "$NAME" >&2 2>/dev/null || true; exit 1; }

# every Node-RED function in Loma's flows must at least parse, as Node-RED
# runs it (with its own `msg`, `node`, `flow`… names in scope)
if command -v node >/dev/null 2>&1; then
  node -e '
    const flows = require(process.argv[1]);
    for (const n of flows) if (n.type === "function") {
      try { new Function("msg", "node", "flow", "context", "global", "env", "RED", n.func); }
      catch (e) { console.error(n.name + ": " + e.message); process.exit(1); }
    }' "$PWD/hub/node-red/flows.json" || fail "a Node-RED function doesn't parse"
fi

if [ "${1:-}" != "--no-build" ]; then
  docker build -q -t "$IMAGE" -f hub/Dockerfile . >/dev/null || fail "image didn't build"
fi
docker image inspect "$IMAGE" >/dev/null 2>&1 || fail "no image $IMAGE"

start() {
  docker run -d --name "$NAME" -p "$PORT:7811" -e LOMA_HOST=localhost -v "$VOLUME:/data" "$IMAGE" >/dev/null
}
wait_for() { # url, seconds
  i=0
  until curl -fsS "$1" >/dev/null 2>&1; do
    i=$((i + 1)); [ "$i" -gt "$2" ] && fail "no answer from $1"; sleep 1
  done
}
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }

start
wait_for "$URL/api/info" 90
echo "hub smoke: Hub is up"

# nothing open inside the container without a login: no Node-RED editor, no
# password-free MQTT port (with --network host these would be the computer's)
EDITOR=$(docker exec "$NAME" curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:1880/ || true)
[ "$EDITOR" != "200" ] || fail "the Node-RED editor is open"
if docker exec "$NAME" mosquitto_pub -h 127.0.0.1 -p 1884 -t loma/hub/demo -m x 2>/dev/null; then
  fail "a password-free MQTT port is open"
fi
if docker exec "$NAME" mosquitto_pub -h 127.0.0.1 -p 1883 -t loma/hub/demo -m x 2>/dev/null; then
  fail "MQTT took a message without a login"
fi
echo "hub smoke: no open editor or password-free MQTT"

# the Hub's own Tailscale passes visitors on from the loopback address: they
# don't get the Hub page, while the Hub's home-network address still opens it
status_at() { docker exec "$NAME" curl -s -o /dev/null -w '%{http_code}' -H 'host: loma-hub:7811' "$1" || true; }
[ "$(status_at http://127.0.0.1:7811/)" = "403" ] || fail "the Hub page opens for Tailscale visitors"
[ "$(status_at http://127.0.0.1:7811/api/info)" = "200" ] || fail "Loma can't reach the Hub through Tailscale"
OWN=$(docker exec "$NAME" hostname -i | awk '{print $1}')
[ "$(status_at "http://$OWN:7811/")" = "200" ] || fail "the Hub page doesn't open at the Hub's own address"
echo "hub smoke: the Hub page is closed to Tailscale"

curl -fsS -X POST -d on=1 "$URL/demo" >/dev/null || fail "demo switch"
CODE=$(curl -fsS "$URL/" | sed -n 's/.*class="code">\([0-9]\{6\}\)<.*/\1/p' | head -1)
[ -n "$CODE" ] || fail "no pairing code on the Hub page"
KEY=$(curl -fsS -X POST -H 'content-type: application/json' -d "{\"code\":\"$CODE\",\"label\":\"smoke\"}" "$URL/api/pair" | json 'd["key"]')
[ -n "$KEY" ] || fail "pairing"
echo "hub smoke: paired"

devices() { curl -fsS -H "authorization: Bearer $KEY" "$URL/api/devices"; }
has() { # device id with a reading
  devices | json "any(x['id']=='$1' and x['last'] for x in d)" | grep -q True
}
i=0
until has demo-bed; do i=$((i + 1)); [ "$i" -gt 60 ] && fail "demo-bed never reported"; sleep 1; done
echo "hub smoke: demo sensors report"

PW=$(docker exec "$NAME" cat /data/mqtt-password)
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -r -t tasmota/discovery/A8032AB12345/config \
  -m '{"mac":"A8032AB12345","t":"garden1","dn":"Garden sensor","md":"Sonoff TH"}'
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t tele/garden1/SENSOR \
  -m '{"Time":"2026-12-05T10:00:00","AM2301":{"Temperature":18.5,"Humidity":61.0}}'
if docker exec "$NAME" mosquitto_pub -p 1883 -u nobody -P wrong -t tele/x/SENSOR -m '{}' 2>/dev/null; then
  fail "the broker let a wrong login in"
fi
i=0
until has tasmota-a8032ab12345; do i=$((i + 1)); [ "$i" -gt 20 ] && fail "the Tasmota sensor never appeared"; sleep 1; done
echo "hub smoke: Tasmota sensor picked up; wrong logins refused"

docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t garden-esp/sensor/soil_moisture/state -m 41.5
i=0
until has esphome-garden-esp; do i=$((i + 1)); [ "$i" -gt 20 ] && fail "the ESPHome sensor never appeared"; sleep 1; done
echo "hub smoke: ESPHome sensor picked up"
# two ESPHome switches: the first seen keeps the device's id, the second is -ch1
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t garden-esp/switch/pump/state -m OFF
sleep 1
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t garden-esp/switch/lamp/state -m OFF

# --- switches -------------------------------------------------------------
sw() { # device: its switch state, or "none"
  devices | json "next((x['switch']['state'] if x.get('switch') else 'none') for x in d if x['id']=='$1')" 2>/dev/null || echo none
}
switch_req() { # device on minutes
  curl -fsS -o /dev/null -w '%{http_code}' -X POST -H "authorization: Bearer $KEY" -H 'content-type: application/json' \
    -d "{\"on\":$2${3:+,\"minutes\":$3}}" "$URL/api/devices/$1/switch"
}
i=0
until [ "$(sw demo-valve)" != "none" ]; do i=$((i + 1)); [ "$i" -gt 40 ] && fail "the demo valve never appeared"; sleep 1; done
# the device login can't send Loma's commands, nor read Loma's messages
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t loma/command/demo-valve -m '{"on":true}' || true
sleep 3
[ "$(sw demo-valve)" != "on" ] || fail "the device login opened a valve"
if docker exec "$NAME" mosquitto_sub -p 1883 -u loma -P "$PW" -t 'loma/#' -C 1 -W 4 >/dev/null 2>&1; then
  fail "the device login can read Loma's messages"
fi
echo "hub smoke: device login kept out of Loma's messages"
# a one-minute watering run, ended by the Hub
[ "$(switch_req demo-valve true 1)" = "202" ] || fail "switching the demo valve"
i=0
until [ "$(sw demo-valve)" = "on" ]; do i=$((i + 1)); [ "$i" -gt 10 ] && fail "the demo valve never opened"; sleep 1; done
i=0
until [ "$(sw demo-valve)" = "off" ]; do i=$((i + 1)); [ "$i" -gt 80 ] && fail "the Hub didn't close the valve"; sleep 1; done
NOW=$(python3 -c 'import time; print(int(time.time()*1000))')
WHO=$(curl -fsS -H "authorization: Bearer $KEY" "$URL/api/devices/demo-valve/switch-history?from=0&to=$NOW" | json '",".join(e["who"] for e in d)')
[ "$WHO" = "smoke,timer" ] || fail "switch history was '$WHO'"
echo "hub smoke: a watering run opened and the Hub closed it"
# a Tasmota relay: its state shows, and switching it sends Tasmota's command
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t stat/garden1/POWER -m ON
i=0
until [ "$(sw tasmota-a8032ab12345)" = "on" ]; do i=$((i + 1)); [ "$i" -gt 15 ] && fail "the Tasmota relay never showed as on"; sleep 1; done
docker exec "$NAME" sh -c "mosquitto_sub -p 1883 -u loma -P '$PW' -t cmnd/garden1/POWER -C 1 -W 15 > /tmp/cmnd" &
sleep 1
[ "$(switch_req tasmota-a8032ab12345 false)" = "202" ] || fail "switching the Tasmota relay"
wait
[ "$(docker exec "$NAME" cat /tmp/cmnd)" = "OFF" ] || fail "no Tasmota POWER command"
echo "hub smoke: Tasmota relay switched"
# an automation: water the demo valve for a minute at the next whole minute (UTC)
api() { # method path body
  curl -fsS -o /dev/null -w '%{http_code}' -X "$1" -H "authorization: Bearer $KEY" \
    -H 'content-type: application/json' -d "$3" "$URL$2"
}
[ "$(api PUT /api/place '{"time_zone":"UTC","location":null}')" = "204" ] || fail "setting the Hub's place"
AT=$(python3 -c 'import time; t=time.gmtime(time.time()+75); print(f"[{t.tm_hour},{t.tm_min}]")')
RULE="{\"name\":\"Smoke watering\",\"switch\":\"demo-valve\",\"when\":{\"type\":\"time\",\"times\":[$AT],\"days\":[]},\"action\":{\"type\":\"on\",\"until\":{\"type\":\"minutes\",\"minutes\":1}}}"
[ "$(api POST /api/automations "$RULE")" = "201" ] || fail "making an automation"
i=0
until [ "$(sw demo-valve)" = "on" ]; do i=$((i + 1)); [ "$i" -gt 150 ] && fail "the automation never opened the valve"; sleep 1; done
i=0
until [ "$(sw demo-valve)" = "off" ]; do i=$((i + 1)); [ "$i" -gt 80 ] && fail "the automation's run never ended"; sleep 1; done
NOW=$(python3 -c 'import time; print(int(time.time()*1000))')
WHO=$(curl -fsS -H "authorization: Bearer $KEY" "$URL/api/devices/demo-valve/switch-history?from=0&to=$NOW" | json '",".join(e["who"] for e in d[-2:])')
[ "$WHO" = "Smoke watering,timer" ] || fail "automation history was '$WHO'"
echo "hub smoke: an automation watered on time and the Hub closed the valve"
# a run carries on across a restart
switch_req demo-valve true 5 >/dev/null
i=0
until [ "$(sw demo-valve)" = "on" ]; do i=$((i + 1)); [ "$i" -gt 10 ] && fail "the demo valve never opened again"; sleep 1; done
ENDS=$(devices | json "next(x['switch']['run_ends'] for x in d if x['id']=='demo-valve')")

# Node-RED keeps where to send commands (written every couple of seconds)
sleep 3
# an older Hub's flows left in the data folder are replaced on the next start
docker exec "$NAME" sed -i 's/"port": "1883"/"port": "1999"/' /data/node-red/flows.json

RESTARTED=$(python3 -c 'import time; print(int(time.time()*1000))')
docker restart "$NAME" >/dev/null
wait_for "$URL/api/info" 90
has demo-bed || fail "devices lost after a restart"
fresh() { devices | json "any(x['id']=='demo-bed' and any(l[2] > $RESTARTED for l in x['last']) for x in d)" | grep -q True; }
i=0
until fresh; do i=$((i + 1)); [ "$i" -gt 60 ] && fail "demo sensors stopped after a restart (old flows kept?)"; sleep 1; done
echo "hub smoke: device flows put back in place and reporting after a restart"
AFTER=$(devices | json "next(x['switch']['run_ends'] for x in d if x['id']=='demo-valve')")
[ "$AFTER" = "$ENDS" ] && [ "$(sw demo-valve)" = "on" ] || fail "the watering run didn't survive the restart ($ENDS → $AFTER)"
echo "hub smoke: a watering run carried on across the restart"
NOW=$(python3 -c 'import time; print(int(time.time()*1000))')
N=$(curl -fsS -H "authorization: Bearer $KEY" "$URL/api/devices/demo-bed/history?kind=moisture&from=0&to=$NOW" | json 'len(d)')
[ "$N" -gt 0 ] || fail "history lost after a restart"
echo "hub smoke: key and history kept after a restart"
# Node-RED still knows the devices after a restart, before they report again
docker exec "$NAME" sh -c "mosquitto_sub -p 1883 -u loma -P '$PW' -t cmnd/garden1/POWER -C 1 -W 15 > /tmp/cmnd" &
sleep 1
[ "$(switch_req tasmota-a8032ab12345 true)" = "202" ] || fail "switching the Tasmota relay after a restart"
wait
[ "$(docker exec "$NAME" cat /tmp/cmnd)" = "ON" ] || fail "Node-RED forgot the Tasmota relay after a restart"
docker exec "$NAME" mosquitto_pub -p 1883 -u loma -P "$PW" -t garden-esp/switch/lamp/state -m ON
i=0
until [ "$(sw esphome-garden-esp-ch1)" = "on" ]; do i=$((i + 1)); [ "$i" -gt 15 ] && fail "the ESPHome lamp changed id after a restart"; sleep 1; done
echo "hub smoke: device commands and channel ids kept after a restart"
echo "hub smoke: ok"
