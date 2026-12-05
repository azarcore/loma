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
  logging: { console: { level: "warn", metrics: false, audit: false } },
};
