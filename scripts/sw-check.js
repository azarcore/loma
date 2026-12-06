// Checks which page the offline service worker hands back when someone opens
// an address. Runs sw.js in Node with stand-ins for the browser's cache and
// network.   node scripts/sw-check.js
const fs = require("fs");
const path = require("path");
const vm = require("vm");

const SCOPE = "https://example.test/loma/";
const pages = {
  [SCOPE]: "app",
  [SCOPE + "index.html"]: "app",
  [SCOPE + "hub/index.html"]: "hub guide",
};

function setup({ online }) {
  const stored = new Map(Object.entries(pages)); // everything cached at install
  const listeners = {};
  const body = (text) => ({ ok: true, text: async () => text, clone() { return this; } });
  const cache = {
    match: async (req) => {
      const url = typeof req === "string" ? req : req.url;
      const key = url.split("?")[0];
      return stored.has(key) ? body(stored.get(key)) : undefined;
    },
    put: async () => {},
    addAll: async () => {},
  };
  const self = {
    CACHE_VERSION: "test",
    APP_FILES: [],
    LAZY_FILES: [],
    registration: { scope: SCOPE },
    location: new URL(SCOPE + "sw.js"),
    addEventListener: (type, fn) => (listeners[type] = fn),
    clients: {},
    navigator: {},
  };
  const context = vm.createContext({
    self,
    importScripts: () => {},
    caches: { open: async () => cache, keys: async () => [] },
    fetch: async (req) => {
      if (!online) throw new Error("offline");
      const url = (typeof req === "string" ? req : req.url).split("?")[0];
      const key = url.endsWith("/") && url !== SCOPE ? url + "index.html" : url;
      return body(pages[key] || "not found");
    },
    URL,
    Request: class {
      constructor(url) {
        this.url = url;
      }
    },
    Response: class {},
    Set,
    Map,
  });
  vm.runInContext(fs.readFileSync(path.join(__dirname, "../crates/loma-web/sw.js"), "utf8"), context);
  return async (url) => {
    let reply;
    listeners.fetch({
      request: { method: "GET", mode: "navigate", url },
      respondWith: (p) => (reply = p),
    });
    if (!reply) return context.fetch({ url }).then((r) => r.text());
    return (await reply).text();
  };
}

const checks = [
  [true, SCOPE, "app"],
  [true, SCOPE + "?week=1", "app"],
  [true, SCOPE + "hub/", "hub guide"],
  [true, SCOPE + "hub/#steps", "hub guide"],
  [false, SCOPE, "app"],
  [false, SCOPE + "hub/", "hub guide"],
];

(async () => {
  let failed = 0;
  for (const [online, url, want] of checks) {
    const open = setup({ online });
    let got;
    try {
      got = await open(url);
    } catch (e) {
      got = "error: " + e.message;
    }
    const ok = got === want;
    if (!ok) failed++;
    console.log(`${ok ? "ok  " : "FAIL"} ${online ? "online " : "offline"} ${url} → ${got}${ok ? "" : ` (want ${want})`}`);
  }
  process.exit(failed ? 1 : 0);
})();
