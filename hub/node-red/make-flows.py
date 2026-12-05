"""Write hub/node-red/flows.json: Loma's device flows for Node-RED.

Every flow turns a kind of device into Loma's MQTT messages:
  loma/announce/<device>       {"name","model","brand","readings":[…]} (retained)
  loma/reading/<device>/<kind> {"value": 32.5, "at": <unix ms>}
Run: python3 hub/node-red/make-flows.py
"""
import json, os

BROKER = "loma-broker"
nodes = [{
    "id": BROKER, "type": "mqtt-broker", "name": "Hub broker",
    "broker": "127.0.0.1", "port": "1883", "clientid": "loma-node-red",
    "autoConnect": True, "usetls": False, "protocolVersion": "4",
    "keepalive": "30", "cleansession": True,
}]

def tab(id, label):
    nodes.append({"id": id, "type": "tab", "label": label, "disabled": False, "info": ""})

def mqtt_in(id, z, topic, wires, x=140, y=80):
    nodes.append({"id": id, "type": "mqtt in", "z": z, "name": topic, "topic": topic, "qos": "1",
                  "datatype": "auto-detect", "broker": BROKER, "nl": False, "rap": True, "rh": 0,
                  "inputs": 0, "x": x, "y": y, "wires": [wires]})

def func(id, z, name, code, wires, x=400, y=80):
    nodes.append({"id": id, "type": "function", "z": z, "name": name, "func": code, "outputs": 1,
                  "timeout": 0, "noerr": 0, "initialize": "", "finalize": "", "libs": [],
                  "x": x, "y": y, "wires": [wires]})

def mqtt_out(id, z, x=680, y=80):
    # topic and retain come from each message
    nodes.append({"id": id, "type": "mqtt out", "z": z, "name": "to the Hub", "topic": "", "qos": "1",
                  "retain": "", "respTopic": "", "contentType": "", "userProps": "", "correl": "",
                  "expiry": "", "broker": BROKER, "x": x, "y": y, "wires": []})

# helpers shared by the device functions (inlined in each)
HELPERS = r"""
const KINDS = ["moisture", "temperature", "humidity", "light", "rain", "battery"];
function reading(id, kind, value) {
  if (typeof value !== "number" || !isFinite(value)) return null;
  return { topic: `loma/reading/${id}/${kind}`, payload: { value, at: Date.now() }, retain: false };
}
// announce once per device, and again when it reports a reading kind not seen before
function announce(id, name, model, brand, kinds) {
  const seen = flow.get("seen") || {};
  const before = seen[id] || [];
  const all = Array.from(new Set(before.concat(kinds))).filter(k => KINDS.includes(k));
  if (all.length === before.length && before.length > 0) return null;
  seen[id] = all;
  flow.set("seen", seen);
  return { topic: `loma/announce/${id}`, payload: { name, model, brand, readings: all }, retain: true };
}
"""

# --- demo sensors ---------------------------------------------------------
tab("tab-demo", "Demo sensors")
mqtt_in("demo-switch", "tab-demo", "loma/hub/demo", ["demo-switch-fn"])
func("demo-switch-fn", "tab-demo", "demo on/off", r"""
const on = String(msg.payload) === "on";
flow.set("on", on);
if (on) return null; // the 30-second tick sends readings from now on
// off: take the demo devices away (empty retained announces clear them)
return [["demo-bed", "demo-lawn", "demo-greenhouse"].map(id => ({ topic: `loma/announce/${id}`, payload: "", retain: true }))];
""", ["demo-out"])
nodes.append({"id": "demo-tick", "type": "inject", "z": "tab-demo", "name": "every 30 s",
              "props": [{"p": "payload"}], "repeat": "30", "crontab": "", "once": True,
              "onceDelay": "3", "topic": "", "payload": "", "payloadType": "date",
              "x": 140, "y": 160, "wires": [["demo-fn"]]})
func("demo-fn", "tab-demo", "demo readings", r"""
if (!flow.get("on")) return null;
const now = Date.now();
const day = ((now / 3600000) % 24) / 24;                 // 0..1 through the day (UTC)
const wave = Math.sin((day - 0.25) * 2 * Math.PI);       // warmest in the afternoon
const slow = Math.sin(now / 86400000 * 2 * Math.PI / 3); // a three-day swing
const at = now;
const out = [];
const send = (id, kind, value) => out.push({ topic: `loma/reading/${id}/${kind}`,
  payload: { value: Math.round(value * 10) / 10, at }, retain: false });
const ann = (id, name, readings) => out.push({ topic: `loma/announce/${id}`,
  payload: { name, model: "Demo sensor", brand: "demo", readings }, retain: true });
ann("demo-bed", "Bed sensor (demo)", ["moisture", "temperature", "battery"]);
ann("demo-lawn", "Lawn sensor (demo)", ["moisture"]);
ann("demo-greenhouse", "Greenhouse sensor (demo)", ["temperature", "humidity"]);
send("demo-bed", "moisture", 32 + 10 * slow - 4 * wave);
send("demo-bed", "temperature", 17 + 7 * wave);
const battery = (flow.get("battery") || 96) - 0.01;
flow.set("battery", Math.max(battery, 20));
send("demo-bed", "battery", battery);
send("demo-lawn", "moisture", 27 + 8 * slow - 6 * wave);
send("demo-greenhouse", "temperature", 23 + 9 * wave);
send("demo-greenhouse", "humidity", 67 - 15 * wave);
return [out];
""", ["demo-out"], y=160)
mqtt_out("demo-out", "tab-demo", y=120)

# --- Shelly (Gen 2 and later) ----------------------------------------------
tab("tab-shelly", "Shelly")
mqtt_in("shelly-in", "tab-shelly", "+/status/+", ["shelly-fn"])
func("shelly-fn", "tab-shelly", "Shelly to Loma", HELPERS + r"""
// topic: <prefix>/status/<component>, prefix like "shellyhtg3-a8032ab12345"
const [prefix, , component] = msg.topic.split("/");
if (!/^shelly/i.test(prefix)) return null;
const p = typeof msg.payload === "object" ? msg.payload : {};
const mac = (prefix.split("-").pop() || prefix).toLowerCase();
const id = `shelly-${mac}`;
const out = [];
if (component.startsWith("temperature:")) out.push(reading(id, "temperature", p.tC));
if (component.startsWith("humidity:")) out.push(reading(id, "humidity", p.rh));
if (component.startsWith("illuminance:")) out.push(reading(id, "light", p.lux));
if (component.startsWith("devicepower:")) out.push(reading(id, "battery", p.battery && p.battery.percent));
const kinds = out.filter(Boolean).map(m => m.topic.split("/")[3]);
if (kinds.length === 0) return null;
const model = prefix.replace(/-[^-]*$/, "");
out.unshift(announce(id, `Shelly ${mac.slice(-4)}`, model, "shelly", kinds));
return [out.filter(Boolean)];
""", ["shelly-out"])
mqtt_out("shelly-out", "tab-shelly")

# --- Tasmota ------------------------------------------------------------------
tab("tab-tasmota", "Tasmota")
mqtt_in("tasmota-disc", "tab-tasmota", "tasmota/discovery/+/config", ["tasmota-disc-fn"])
func("tasmota-disc-fn", "tab-tasmota", "remember devices", r"""
const p = typeof msg.payload === "object" ? msg.payload : null;
if (!p || !p.t || !p.mac) return null;
const known = flow.get("known") || {};
known[p.t] = { mac: String(p.mac).toLowerCase(), name: p.dn || p.t, model: p.md || "Tasmota" };
flow.set("known", known);
return null;
""", [])
mqtt_in("tasmota-in", "tab-tasmota", "tele/+/SENSOR", ["tasmota-fn"], y=160)
func("tasmota-fn", "tab-tasmota", "Tasmota to Loma", HELPERS + r"""
const t = msg.topic.split("/")[1];
const p = typeof msg.payload === "object" ? msg.payload : null;
if (!p) return null;
const known = (flow.get("known") || {})[t];
const id = `tasmota-${known ? known.mac : t.toLowerCase().replace(/[^a-z0-9_-]/g, "")}`;
const out = [];
// sensors report as {"<Sensor>": {"Temperature": …, "Humidity": …}}
for (const [key, v] of Object.entries(p)) {
  if (!v || typeof v !== "object") continue;
  out.push(reading(id, "temperature", v.Temperature));
  out.push(reading(id, "humidity", v.Humidity));
  out.push(reading(id, "light", v.Illuminance));
  out.push(reading(id, "moisture", v.Moisture));
}
const readings = out.filter(Boolean);
if (readings.length === 0) return null;
const kinds = readings.map(m => m.topic.split("/")[3]);
const a = announce(id, known ? known.name : t, known ? known.model : "Tasmota", "tasmota", kinds);
return [[a].concat(readings).filter(Boolean)];
""", ["tasmota-out"], y=160)
mqtt_out("tasmota-out", "tab-tasmota", y=160)

# --- ESPHome -----------------------------------------------------------------
tab("tab-esphome", "ESPHome")
mqtt_in("esphome-in", "tab-esphome", "+/sensor/+/state", ["esphome-fn"])
func("esphome-fn", "tab-esphome", "ESPHome to Loma", HELPERS + r"""
// topic: <node>/sensor/<sensor>/state; sensors named after Loma's readings
// ("node" is Node-RED's own name inside a function, so the device is "device")
const [device, , sensor] = msg.topic.split("/");
const kind = KINDS.find(k => sensor.toLowerCase().includes(k));
const value = Number(msg.payload);
if (!kind || !isFinite(value)) return null;
const id = `esphome-${device.toLowerCase().replace(/[^a-z0-9_-]/g, "")}`;
return [[announce(id, device, "ESPHome", "esphome", [kind]), reading(id, kind, value)].filter(Boolean)];
""", ["esphome-out"])
mqtt_out("esphome-out", "tab-esphome")

here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "flows.json"), "w") as f:
    json.dump(nodes, f, indent=1)
print(f"wrote {len(nodes)} nodes")
