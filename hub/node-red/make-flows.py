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
const KINDS = ["moisture", "temperature", "humidity", "light", "rain", "battery", "power"];
function reading(id, kind, value) {
  if (typeof value !== "number" || !isFinite(value)) return null;
  return { topic: `loma/reading/${id}/${kind}`, payload: { value, at: Date.now() }, retain: false };
}
// a switch's state as the device reports it
function state(id, on) {
  return { topic: `loma/state/${id}`, payload: { on: !!on, at: Date.now() }, retain: false };
}
// announce once per device, and again when it shows a reading kind (or a
// switch) not seen before
function announce(id, name, model, brand, kinds, isSwitch) {
  const seen = flow.get("seen") || {};
  const before = seen[id] || { readings: [], sw: false };
  const all = Array.from(new Set(before.readings.concat(kinds))).filter(k => KINDS.includes(k));
  const sw = before.sw || !!isSwitch;
  if (seen[id] && all.length === before.readings.length && sw === before.sw) return null;
  seen[id] = { readings: all, sw };
  flow.set("seen", seen);
  const payload = { name, model, brand, readings: all };
  if (sw) payload.switch = true;
  return { topic: `loma/announce/${id}`, payload, retain: true };
}
// where to send a switch's commands (device id → brand details)
function remember(id, target) {
  const t = flow.get("targets", "keep") || {};
  t[id] = target;
  flow.set("targets", t, "keep");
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
return [["demo-bed", "demo-lawn", "demo-greenhouse", "demo-valve", "demo-light"].map(id => ({ topic: `loma/announce/${id}`, payload: "", retain: true }))];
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
out.push({ topic: "loma/announce/demo-valve", retain: true,
  payload: { name: "Bed valve (demo)", model: "Demo valve", brand: "demo", readings: [], switch: true, kind: "valve" } });
out.push({ topic: "loma/announce/demo-light", retain: true,
  payload: { name: "Porch light (demo)", model: "Demo light", brand: "demo", readings: [], switch: true, kind: "light" } });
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
mqtt_in("demo-cmd", "tab-demo", "loma/command/+", ["demo-cmd-fn"], y=240)
func("demo-cmd-fn", "tab-demo", "demo switches", r"""
// the demo valve and light answer like real ones: half a second later, and
// they honour their own off-timer
const id = msg.topic.split("/")[2];
if (!["demo-valve", "demo-light"].includes(id) || !flow.get("on")) return null;
const p = typeof msg.payload === "object" ? msg.payload : {};
const report = on => node.send({ topic: `loma/state/${id}`, payload: { on, at: Date.now() }, retain: false });
const timers = context.get("timers") || {};
if (timers[id]) { clearTimeout(timers[id]); delete timers[id]; }
setTimeout(() => report(!!p.on), 500);
if (p.on && p.auto_off_s > 0) timers[id] = setTimeout(() => report(false), p.auto_off_s * 1000);
context.set("timers", timers);
return null;
""", ["demo-out"], y=240)

# --- Shelly (Gen 2 and later) ----------------------------------------------
tab("tab-shelly", "Shelly")
mqtt_in("shelly-in", "tab-shelly", "+/status/+", ["shelly-fn"])
func("shelly-fn", "tab-shelly", "Shelly to Loma", HELPERS + r"""
// topic: <prefix>/status/<component>, prefix like "shellyhtg3-a8032ab12345"
const [prefix, , component] = msg.topic.split("/");
if (!/^shelly/i.test(prefix)) return null;
const p = typeof msg.payload === "object" ? msg.payload : {};
const mac = (prefix.split("-").pop() || prefix).toLowerCase().replace(/[^a-z0-9]/g, "");
const id = `shelly-${mac}`;
const model = prefix.replace(/-[^-]*$/, "");
if (component.startsWith("switch:")) {
  // a relay channel: channel 0 is the device itself, others "-ch<n>"
  const n = Number(component.split(":")[1]) || 0;
  const ch = n === 0 ? id : `${id}-ch${n}`;
  remember(ch, { prefix, n });
  const out = [state(ch, p.output)];
  if (n === 0) out.push(reading(id, "power", p.apower));
  const kinds = n === 0 && typeof p.apower === "number" ? ["power"] : [];
  out.unshift(announce(ch, `Shelly ${mac.slice(-4)}${n ? " " + (n + 1) : ""}`, model, "shelly", kinds, true));
  return [out.filter(Boolean)];
}
const out = [];
if (component.startsWith("temperature:")) out.push(reading(id, "temperature", p.tC));
if (component.startsWith("humidity:")) out.push(reading(id, "humidity", p.rh));
if (component.startsWith("illuminance:")) out.push(reading(id, "light", p.lux));
if (component.startsWith("devicepower:")) out.push(reading(id, "battery", p.battery && p.battery.percent));
const kinds = out.filter(Boolean).map(m => m.topic.split("/")[3]);
if (kinds.length === 0) return null;
out.unshift(announce(id, `Shelly ${mac.slice(-4)}`, model, "shelly", kinds));
return [out.filter(Boolean)];
""", ["shelly-out"])
mqtt_out("shelly-out", "tab-shelly")
mqtt_in("shelly-cmd", "tab-shelly", "loma/command/+", ["shelly-cmd-fn"], y=160)
func("shelly-cmd-fn", "tab-shelly", "Loma to Shelly", r"""
// Shelly's own MQTT RPC; toggle_after is the device's safety off-timer
const id = msg.topic.split("/")[2];
const t = (flow.get("targets", "keep") || {})[id];
if (!t) return null;
const p = typeof msg.payload === "object" ? msg.payload : {};
const params = { id: t.n, on: !!p.on };
if (p.on && p.auto_off_s > 0) params.toggle_after = p.auto_off_s;
return { topic: `${t.prefix}/rpc`, payload: { id: Date.now() % 1000000, src: "loma-hub", method: "Switch.Set", params }, retain: false };
""", ["shelly-out"], y=160)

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
mqtt_in("tasmota-power", "tab-tasmota", "stat/+/+", ["tasmota-power-fn"], y=240)
func("tasmota-power-fn", "tab-tasmota", "Tasmota relays to Loma", HELPERS + r"""
// stat/<topic>/POWER or POWER<n>: "ON" / "OFF"
const [, t, key] = msg.topic.split("/");
if (!/^POWER[0-9]*$/.test(key)) return null;
const n = key === "POWER" ? 1 : Number(key.slice(5));
const known = (flow.get("known") || {})[t];
const base = `tasmota-${known ? known.mac : t.toLowerCase().replace(/[^a-z0-9_-]/g, "")}`;
const ch = n <= 1 ? base : `${base}-ch${n - 1}`;
remember(ch, { t, key, n });
const name = (known ? known.name : t) + (n > 1 ? ` ${n}` : "");
const a = announce(ch, name, known ? known.model : "Tasmota", "tasmota", [], true);
return [[a, state(ch, String(msg.payload).toUpperCase() === "ON")].filter(Boolean)];
""", ["tasmota-out"], y=240)
mqtt_in("tasmota-cmd", "tab-tasmota", "loma/command/+", ["tasmota-cmd-fn"], y=320)
func("tasmota-cmd-fn", "tab-tasmota", "Loma to Tasmota", r"""
// PulseTime is Tasmota's own off-timer: set for timed runs, cleared otherwise
const id = msg.topic.split("/")[2];
const t = (flow.get("targets", "keep") || {})[id];
if (!t) return null;
const p = typeof msg.payload === "object" ? msg.payload : {};
const out = [];
if (p.on) {
  const s = p.auto_off_s > 0 ? p.auto_off_s : 0;
  const pulse = s === 0 ? 0 : (s <= 11 ? s * 10 : 100 + s);
  out.push({ topic: `cmnd/${t.t}/PulseTime${t.n}`, payload: String(pulse), retain: false });
}
out.push({ topic: `cmnd/${t.t}/${t.key}`, payload: p.on ? "ON" : "OFF", retain: false });
return [out];
""", ["tasmota-out"], y=320)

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
mqtt_in("esphome-sw", "tab-esphome", "+/switch/+/state", ["esphome-sw-fn"], y=160)
func("esphome-sw-fn", "tab-esphome", "ESPHome switches to Loma", HELPERS + r"""
// <device>/switch/<name>/state: "ON" / "OFF"; the first switch of a device
// is the device itself, others "-ch<n>" in the order they're seen
const [device, , name] = msg.topic.split("/");
const base = `esphome-${device.toLowerCase().replace(/[^a-z0-9_-]/g, "")}`;
const order = flow.get("order", "keep") || {};
order[device] = order[device] || [];
if (!order[device].includes(name)) order[device].push(name);
flow.set("order", order, "keep");
const i = order[device].indexOf(name);
const ch = i === 0 ? base : `${base}-ch${i}`;
remember(ch, { device, name });
const a = announce(ch, `${device} ${name}`, "ESPHome", "esphome", [], true);
return [[a, state(ch, String(msg.payload).toUpperCase() === "ON")].filter(Boolean)];
""", ["esphome-out"], y=160)
mqtt_in("esphome-cmd", "tab-esphome", "loma/command/+", ["esphome-cmd-fn"], y=240)
func("esphome-cmd-fn", "tab-esphome", "Loma to ESPHome", r"""
// ESPHome has no off-timer of its own: the Hub's timer is the only one
const id = msg.topic.split("/")[2];
const t = (flow.get("targets", "keep") || {})[id];
if (!t) return null;
const on = typeof msg.payload === "object" && msg.payload.on;
return { topic: `${t.device}/switch/${t.name}/command`, payload: on ? "ON" : "OFF", retain: false };
""", ["esphome-out"], y=240)

here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "flows.json"), "w") as f:
    json.dump(nodes, f, indent=1)
print(f"wrote {len(nodes)} nodes")
