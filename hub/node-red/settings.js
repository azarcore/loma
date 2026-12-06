// Node-RED inside Loma Hub: only reachable from inside the container. People
// never open it; Loma's flows translate devices into Loma's MQTT messages.
module.exports = {
  uiHost: "127.0.0.1",
  uiPort: 1880,
  // no editor and no admin API at all: the flows are Loma's
  httpAdminRoot: false,
  disableEditor: true,
  flowFile: "flows.json",
  credentialSecret: false,
  editorTheme: { projects: { enabled: false } },
  // where each switch's commands go, and ESPHome's channel order, survive a
  // restart (the "keep" store, on disk); everything else stays in memory
  contextStorage: {
    default: { module: "memory" },
    keep: { module: "localfilesystem", config: { flushInterval: 2 } },
  },
  logging: { console: { level: "warn", metrics: false, audit: false } },
};
