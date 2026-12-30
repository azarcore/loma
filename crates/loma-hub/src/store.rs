//! Everything the Hub keeps, in one SQLite file: devices, readings, settings,
//! the open pairing code and paired keys.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::pairing::{CODE_LIFE_MS, key_hash, new_code, new_key};
use crate::rules::{Place, Rule, RuleEvent, RuleState};

/// A rule as kept: everything but its id and pause (their own columns).
fn rule_body(rule: &Rule) -> String {
    serde_json::to_string(&Rule {
        id: 0,
        paused: false,
        paused_reason: None,
        ..rule.clone()
    })
    .unwrap_or_default()
}

/// How long readings are kept (ms).
pub const KEEP_MS: i64 = 365 * 86_400_000;
/// The most points a history answer has.
pub const MAX_POINTS: i64 = 300;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("no such device")]
    NoDevice,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// What a sensor measures. Stored and sent as its lower-case name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingKind {
    Moisture,
    Temperature,
    Humidity,
    Light,
    Rain,
    Battery,
    /// Watts (plugs that report it).
    Power,
}

impl ReadingKind {
    pub const ALL: [ReadingKind; 7] = [
        ReadingKind::Moisture,
        ReadingKind::Temperature,
        ReadingKind::Humidity,
        ReadingKind::Light,
        ReadingKind::Rain,
        ReadingKind::Battery,
        ReadingKind::Power,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ReadingKind::Moisture => "moisture",
            ReadingKind::Temperature => "temperature",
            ReadingKind::Humidity => "humidity",
            ReadingKind::Light => "light",
            ReadingKind::Rain => "rain",
            ReadingKind::Battery => "battery",
            ReadingKind::Power => "power",
        }
    }

    pub fn parse(s: &str) -> Option<ReadingKind> {
        ReadingKind::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// Whether the person has looked at a device yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    New,
    Kept,
    Hidden,
}

impl DeviceState {
    fn name(self) -> &'static str {
        match self {
            DeviceState::New => "new",
            DeviceState::Kept => "kept",
            DeviceState::Hidden => "hidden",
        }
    }

    fn parse(s: &str) -> DeviceState {
        match s {
            "kept" => DeviceState::Kept,
            "hidden" => DeviceState::Hidden,
            _ => DeviceState::New,
        }
    }
}

/// What a device says about itself (from Node-RED).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Announce {
    pub name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub readings: Vec<ReadingKind>,
    /// It can be switched on and off.
    #[serde(default)]
    pub switch: bool,
    /// What the device says it switches, if it knows.
    #[serde(default)]
    pub kind: Option<SwitchKind>,
}

/// What a switch switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchKind {
    Valve,
    Plug,
    Light,
    Other,
}

impl SwitchKind {
    fn name(self) -> &'static str {
        match self {
            SwitchKind::Valve => "valve",
            SwitchKind::Plug => "plug",
            SwitchKind::Light => "light",
            SwitchKind::Other => "other",
        }
    }

    fn parse(s: &str) -> SwitchKind {
        match s {
            "valve" => SwitchKind::Valve,
            "plug" => SwitchKind::Plug,
            "light" => SwitchKind::Light,
            _ => SwitchKind::Other,
        }
    }
}

/// What a switch is doing, as its device last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchState {
    Unknown,
    On,
    Off,
    /// It wouldn't switch off; the Hub keeps trying.
    Failed,
}

impl SwitchState {
    fn name(self) -> &'static str {
        match self {
            SwitchState::Unknown => "unknown",
            SwitchState::On => "on",
            SwitchState::Off => "off",
            SwitchState::Failed => "failed",
        }
    }

    fn parse(s: &str) -> SwitchState {
        match s {
            "on" => SwitchState::On,
            "off" => SwitchState::Off,
            "failed" => SwitchState::Failed,
            _ => SwitchState::Unknown,
        }
    }
}

/// A switch's settings and state.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwitchInfo {
    pub kind: SwitchKind,
    pub state: SwitchState,
    /// The run time used when none is given (valves) — minutes.
    pub minutes: u32,
    /// When the current timed run ends (unix ms).
    pub run_ends: Option<i64>,
    /// When the state last changed.
    pub changed: Option<i64>,
}

/// Who switched it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// A paired phone or browser (key id).
    Key(i64),
    /// A timed run ended.
    Timer,
    /// Someone switched it at the device, or the device did.
    Device,
    /// The Hub closed it after starting up.
    Restart,
    /// An automation (its name when it fired).
    Rule(String),
}

impl Who {
    fn store(&self) -> String {
        match self {
            Who::Key(id) => format!("key:{id}"),
            Who::Timer => "timer".into(),
            Who::Device => "device".into(),
            Who::Restart => "restart".into(),
            Who::Rule(name) => format!("rule:{name}"),
        }
    }

    fn load(s: &str) -> Who {
        match s {
            "timer" => Who::Timer,
            "restart" => Who::Restart,
            s if s.starts_with("rule:") => Who::Rule(s["rule:".len()..].to_string()),
            s => s
                .strip_prefix("key:")
                .and_then(|n| n.parse().ok())
                .map_or(Who::Device, Who::Key),
        }
    }
}

/// One on or off in a switch's history.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchEvent {
    pub at: i64,
    pub on: bool,
    pub who: Who,
}

/// The kind of a newly announced switch: what it says, else words in its
/// name or model, else "other".
pub fn guess_kind(a: &Announce) -> SwitchKind {
    if let Some(k) = a.kind {
        return k;
    }
    let words = format!("{} {}", a.name, a.model).to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if has(&["valve", "water", "irrigation", "sprinkler"]) {
        SwitchKind::Valve
    } else if has(&["plug", "socket", "outlet"]) {
        SwitchKind::Plug
    } else if has(&["light", "lamp", "bulb"]) {
        SwitchKind::Light
    } else {
        SwitchKind::Other
    }
}

/// A device as Loma sees it, with its latest value of each reading.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub model: String,
    pub brand: String,
    pub readings: Vec<ReadingKind>,
    pub state: DeviceState,
    /// (reading, value, unix ms)
    pub last: Vec<(ReadingKind, f64, i64)>,
    /// Present when it can be switched.
    pub switch: Option<SwitchInfo>,
}

fn switch_row(r: &rusqlite::Row) -> rusqlite::Result<SwitchInfo> {
    Ok(SwitchInfo {
        kind: SwitchKind::parse(&r.get::<_, String>(0)?),
        state: SwitchState::parse(&r.get::<_, String>(1)?),
        minutes: r.get(2)?,
        run_ends: r.get(3)?,
        changed: r.get(4)?,
    })
}

pub struct Store {
    db: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, model TEXT NOT NULL, brand TEXT NOT NULL,
    readings TEXT NOT NULL, state TEXT NOT NULL, renamed INTEGER NOT NULL DEFAULT 0,
    announced INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS readings (
    device TEXT NOT NULL, kind TEXT NOT NULL, at INTEGER NOT NULL, value REAL NOT NULL);
CREATE INDEX IF NOT EXISTS readings_by_time ON readings (device, kind, at);
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS codes (code TEXT NOT NULL, created INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS switches (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, kind_set INTEGER NOT NULL DEFAULT 0,
    minutes INTEGER NOT NULL DEFAULT 10, state TEXT NOT NULL DEFAULT 'unknown',
    changed INTEGER, run_ends INTEGER);
CREATE TABLE IF NOT EXISTS switch_events (
    device TEXT NOT NULL, at INTEGER NOT NULL, is_on INTEGER NOT NULL, who TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS switch_events_by_time ON switch_events (device, at);
CREATE TABLE IF NOT EXISTS rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL, paused INTEGER NOT NULL DEFAULT 0,
    paused_reason TEXT);
CREATE TABLE IF NOT EXISTS rule_state (
    rule INTEGER PRIMARY KEY, last_fired INTEGER, strikes INTEGER NOT NULL DEFAULT 0,
    last_due INTEGER);
CREATE TABLE IF NOT EXISTS rule_events (
    rule INTEGER NOT NULL, at INTEGER NOT NULL, outcome TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS rule_events_by_time ON rule_events (rule, at);
CREATE TABLE IF NOT EXISTS keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT, hash BLOB NOT NULL UNIQUE, label TEXT NOT NULL, created INTEGER NOT NULL);
";

/// Hub 0.3.0 and older gave a removed pairing's or automation's number to the
/// next one, which then took over its history. Rebuild those two tables so
/// numbers are never used twice, starting past every number in the history.
fn retire_numbers(c: &mut Connection) -> rusqlite::Result<()> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (table, used) in [
        (
            "keys",
            "SELECT MAX(CAST(substr(who, 5) AS INTEGER)) FROM switch_events WHERE who LIKE 'key:%'",
        ),
        (
            "rules",
            "SELECT MAX(n) FROM (SELECT MAX(rule) AS n FROM rule_events
             UNION ALL SELECT MAX(rule) FROM rule_state)",
        ),
    ] {
        let made: String = tx.query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )?;
        if made.contains("AUTOINCREMENT") {
            continue;
        }
        tx.execute_batch(&format!("ALTER TABLE {table} RENAME TO old_{table};"))?;
        tx.execute_batch(SCHEMA)?;
        let columns = match table {
            "keys" => "id, hash, label, created",
            _ => "id, body, paused, paused_reason",
        };
        tx.execute_batch(&format!(
            "INSERT INTO {table} ({columns}) SELECT {columns} FROM old_{table};
             DROP TABLE old_{table};"
        ))?;
        let highest: i64 = tx.query_row(
            &format!("SELECT MAX(IFNULL((SELECT MAX(id) FROM {table}), 0), IFNULL(({used}), 0))"),
            [],
            |r| r.get(0),
        )?;
        tx.execute("DELETE FROM sqlite_sequence WHERE name = ?1", [table])?;
        tx.execute(
            "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)",
            params![table, highest],
        )?;
    }
    tx.commit()
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        Store::with(Connection::open(path)?)
    }

    pub fn memory() -> Result<Store> {
        Store::with(Connection::open_in_memory()?)
    }

    fn with(mut c: Connection) -> Result<Store> {
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        c.execute_batch(SCHEMA)?;
        retire_numbers(&mut c)?;
        Ok(Store { db: Mutex::new(c) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A device announced itself: new ones start as New; a name the person
    /// changed is kept.
    pub fn announce(&self, id: &str, a: Announce, now: i64) -> Result<()> {
        let readings = serde_json::to_string(&a.readings).unwrap_or_else(|_| "[]".into());
        if a.switch {
            self.db().execute(
                "INSERT INTO switches (id, kind) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET
                   kind = CASE WHEN kind_set THEN kind ELSE excluded.kind END",
                params![id, guess_kind(&a).name()],
            )?;
        }
        self.db().execute(
            "INSERT INTO devices (id, name, model, brand, readings, state, announced)
             VALUES (?1, ?2, ?3, ?4, ?5, 'new', ?6)
             ON CONFLICT(id) DO UPDATE SET
               name = CASE WHEN renamed THEN name ELSE excluded.name END,
               model = excluded.model, brand = excluded.brand,
               readings = excluded.readings, announced = excluded.announced",
            params![id, a.name, a.model, a.brand, readings, now],
        )?;
        Ok(())
    }

    pub fn record(&self, id: &str, kind: ReadingKind, value: f64, at: i64) -> Result<()> {
        self.db().execute(
            "INSERT INTO readings (device, kind, at, value) VALUES (?1, ?2, ?3, ?4)",
            params![id, kind.name(), at, value],
        )?;
        Ok(())
    }

    /// Every announced device, with its latest readings.
    pub fn devices(&self) -> Result<Vec<Device>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT id, name, model, brand, readings, state FROM devices ORDER BY name, id",
        )?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut last_q = db
            .prepare("SELECT kind, value, MAX(at) FROM readings WHERE device = ?1 GROUP BY kind")?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, model, brand, readings, state) = row?;
            let mut last = Vec::new();
            for l in last_q.query_map([&id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })? {
                let (kind, value, at) = l?;
                if let Some(k) = ReadingKind::parse(&kind) {
                    last.push((k, value, at));
                }
            }
            last.sort_by_key(|l| l.0 as u8);
            let switch = db
                .query_row(
                    "SELECT kind, state, minutes, run_ends, changed FROM switches WHERE id = ?1",
                    [&id],
                    switch_row,
                )
                .optional()?;
            out.push(Device {
                id,
                name,
                model,
                brand,
                readings: serde_json::from_str(&readings).unwrap_or_default(),
                state: DeviceState::parse(&state),
                last,
                switch,
            });
        }
        Ok(out)
    }

    /// Rename a device and/or mark it kept or hidden.
    pub fn set_device(
        &self,
        id: &str,
        name: Option<String>,
        state: Option<DeviceState>,
    ) -> Result<()> {
        let db = self.db();
        let n = db.execute("UPDATE devices SET id = id WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(StoreError::NoDevice);
        }
        if let Some(name) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
            db.execute(
                "UPDATE devices SET name = ?2, renamed = 1 WHERE id = ?1",
                params![id, name],
            )?;
        }
        if let Some(state) = state {
            db.execute(
                "UPDATE devices SET state = ?2 WHERE id = ?1",
                params![id, state.name()],
            )?;
        }
        Ok(())
    }

    /// Readings of one kind between `from` and `to` (ms), oldest first; when
    /// there are more than `MAX_POINTS`, each point averages a stretch of time.
    pub fn history(
        &self,
        id: &str,
        kind: ReadingKind,
        from: i64,
        to: i64,
    ) -> Result<Vec<(i64, f64)>> {
        let db = self.db();
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM readings WHERE device = ?1 AND kind = ?2 AND at BETWEEN ?3 AND ?4",
            params![id, kind.name(), from, to],
            |r| r.get(0),
        )?;
        let (sql, width) = if count <= MAX_POINTS {
            ("SELECT at, value FROM readings WHERE device = ?1 AND kind = ?2 AND at BETWEEN ?3 AND ?4
              ORDER BY at", 1)
        } else {
            (
                "SELECT CAST(AVG(at) AS INTEGER), AVG(value) FROM readings
              WHERE device = ?1 AND kind = ?2 AND at BETWEEN ?3 AND ?4
              GROUP BY (at - ?3) / ?5 ORDER BY 1",
                ((to - from) / MAX_POINTS + 1).max(1),
            )
        };
        let mut q = db.prepare(sql)?;
        let map = |r: &rusqlite::Row| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?));
        let rows: Vec<(i64, f64)> = if width == 1 {
            q.query_map(params![id, kind.name(), from, to], map)?
                .collect::<rusqlite::Result<_>>()?
        } else {
            q.query_map(params![id, kind.name(), from, to, width], map)?
                .collect::<rusqlite::Result<_>>()?
        };
        Ok(rows)
    }

    /// Drop readings and switch history older than a year; how many went.
    pub fn prune(&self, now: i64) -> Result<usize> {
        let db = self.db();
        let n = db.execute("DELETE FROM readings WHERE at < ?1", [now - KEEP_MS])?
            + db.execute("DELETE FROM rule_events WHERE at < ?1", [now - KEEP_MS])?;
        Ok(n + db.execute("DELETE FROM switch_events WHERE at < ?1", [now - KEEP_MS])?)
    }

    /// The person's choice of kind and default run time for a switch.
    pub fn set_switch(
        &self,
        id: &str,
        kind: Option<SwitchKind>,
        minutes: Option<u32>,
    ) -> Result<()> {
        let db = self.db();
        if db.execute("UPDATE switches SET id = id WHERE id = ?1", [id])? == 0 {
            return Err(StoreError::NoDevice);
        }
        if let Some(k) = kind {
            db.execute(
                "UPDATE switches SET kind = ?2, kind_set = 1 WHERE id = ?1",
                params![id, k.name()],
            )?;
        }
        if let Some(m) = minutes {
            db.execute(
                "UPDATE switches SET minutes = ?2 WHERE id = ?1",
                params![id, m],
            )?;
        }
        Ok(())
    }

    /// The switch's settings and state, if it is one.
    pub fn switch_info(&self, id: &str) -> Result<Option<SwitchInfo>> {
        Ok(self
            .db()
            .query_row(
                "SELECT kind, state, minutes, run_ends, changed FROM switches WHERE id = ?1",
                [id],
                switch_row,
            )
            .optional()?)
    }

    pub fn switch_state(&self, id: &str, state: SwitchState, at: i64) -> Result<()> {
        self.db().execute(
            "UPDATE switches SET state = ?2, changed = ?3 WHERE id = ?1",
            params![id, state.name(), at],
        )?;
        Ok(())
    }

    /// Start (Some end) or clear (None) a switch's timed run.
    pub fn set_run(&self, id: &str, ends: Option<i64>) -> Result<()> {
        self.db().execute(
            "UPDATE switches SET run_ends = ?2 WHERE id = ?1",
            params![id, ends],
        )?;
        Ok(())
    }

    /// Switches with a timed run going: (id, ends).
    pub fn runs(&self) -> Result<Vec<(String, i64)>> {
        let db = self.db();
        let mut q =
            db.prepare("SELECT id, run_ends FROM switches WHERE run_ends IS NOT NULL ORDER BY id")?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn log_switch(&self, id: &str, e: SwitchEvent) -> Result<()> {
        self.db().execute(
            "INSERT INTO switch_events (device, at, is_on, who) VALUES (?1, ?2, ?3, ?4)",
            params![id, e.at, e.on, e.who.store()],
        )?;
        Ok(())
    }

    /// A switch's ons and offs between two times, oldest first.
    pub fn switch_history(&self, id: &str, from: i64, to: i64) -> Result<Vec<SwitchEvent>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT at, is_on, who FROM switch_events WHERE device = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY at",
        )?;
        let rows = q
            .query_map(params![id, from, to], |r| {
                Ok(SwitchEvent {
                    at: r.get(0)?,
                    on: r.get(1)?,
                    who: Who::load(&r.get::<_, String>(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The label of a paired key, if it is still paired.
    pub fn key_label(&self, key_id: i64) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row("SELECT label FROM keys WHERE id = ?1", [key_id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// When a switch last really changed (its history's latest on or off).
    pub fn last_switched(&self, id: &str) -> Result<Option<i64>> {
        Ok(self.db().query_row(
            "SELECT MAX(at) FROM switch_events WHERE device = ?1",
            [id],
            |r| r.get(0),
        )?)
    }

    /// A device's latest value of one reading: (value, unix ms).
    pub fn latest_reading(&self, id: &str, kind: ReadingKind) -> Result<Option<(f64, i64)>> {
        Ok(self
            .db()
            .query_row(
                "SELECT value, at FROM readings WHERE device = ?1 AND kind = ?2
                 ORDER BY at DESC LIMIT 1",
                params![id, kind.name()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    // --- automations ---------------------------------------------------

    pub fn add_rule(&self, rule: &Rule) -> Result<i64> {
        let db = self.db();
        db.execute(
            "INSERT INTO rules (body, paused, paused_reason) VALUES (?1, ?2, ?3)",
            params![rule_body(rule), rule.paused, rule.paused_reason],
        )?;
        Ok(db.last_insert_rowid())
    }

    pub fn update_rule(&self, rule: &Rule) -> Result<()> {
        let n = self.db().execute(
            "UPDATE rules SET body = ?2, paused = ?3, paused_reason = ?4 WHERE id = ?1",
            params![rule.id, rule_body(rule), rule.paused, rule.paused_reason],
        )?;
        if n == 0 {
            return Err(StoreError::NoDevice);
        }
        Ok(())
    }

    /// The rule goes; its events stay (history keeps its name).
    pub fn remove_rule(&self, id: i64) -> Result<()> {
        let db = self.db();
        db.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        db.execute("DELETE FROM rule_state WHERE rule = ?1", [id])?;
        Ok(())
    }

    pub fn rules(&self) -> Result<Vec<Rule>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id, body, paused, paused_reason FROM rules ORDER BY id")?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, body, paused, paused_reason)| {
                let r: Rule = serde_json::from_str(&body).ok()?;
                Some(Rule {
                    id,
                    paused,
                    paused_reason,
                    ..r
                })
            })
            .collect())
    }

    pub fn set_paused(&self, id: i64, paused: bool, reason: Option<String>) -> Result<()> {
        self.db().execute(
            "UPDATE rules SET paused = ?2, paused_reason = ?3 WHERE id = ?1",
            params![id, paused, reason],
        )?;
        Ok(())
    }

    pub fn rule_state(&self, id: i64) -> Result<RuleState> {
        Ok(self
            .db()
            .query_row(
                "SELECT last_fired, strikes, last_due FROM rule_state WHERE rule = ?1",
                [id],
                |r| {
                    Ok(RuleState {
                        last_fired: r.get(0)?,
                        strikes: r.get(1)?,
                        last_due: r.get(2)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn set_rule_state(&self, id: i64, st: &RuleState) -> Result<()> {
        self.db().execute(
            "INSERT INTO rule_state (rule, last_fired, strikes, last_due) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(rule) DO UPDATE SET last_fired = excluded.last_fired,
               strikes = excluded.strikes, last_due = excluded.last_due",
            params![id, st.last_fired, st.strikes, st.last_due],
        )?;
        Ok(())
    }

    pub fn log_rule(&self, e: &RuleEvent) -> Result<()> {
        self.db().execute(
            "INSERT INTO rule_events (rule, at, outcome) VALUES (?1, ?2, ?3)",
            params![
                e.rule,
                e.at,
                serde_json::to_string(&e.outcome).unwrap_or_default()
            ],
        )?;
        Ok(())
    }

    /// A rule's firings and skips between two times, oldest first.
    pub fn rule_events(&self, id: i64, from: i64, to: i64) -> Result<Vec<RuleEvent>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT at, outcome FROM rule_events WHERE rule = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY at",
        )?;
        let rows = q
            .query_map(params![id, from, to], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(at, o)| {
                Some(RuleEvent {
                    rule: id,
                    at,
                    outcome: serde_json::from_str(&o).ok()?,
                })
            })
            .collect())
    }

    /// The garden's time zone and place (empty until Loma sets them).
    pub fn place(&self) -> Result<Place> {
        Ok(self
            .setting("place")?
            .and_then(|p| serde_json::from_str(&p).ok())
            .unwrap_or_default())
    }

    pub fn set_place(&self, place: &Place) -> Result<()> {
        if let Some(z) = &place.time_zone
            && jiff::tz::TimeZone::get(z).is_err()
        {
            return Err(StoreError::Invalid(format!("unknown time zone {z}")));
        }
        // taking the place away from rules that need the sun isn't allowed
        if place.location.is_none()
            && self.place()?.location.is_some()
            && self.rules()?.iter().any(crate::rules::uses_sun)
        {
            return Err(StoreError::Invalid(
                "some automations use sunrise or sunset: keep the garden's place".into(),
            ));
        }
        if let Some(l) = place.location
            && !(l.lat.abs() <= 90.0 && l.lon.abs() <= 180.0)
        {
            return Err(StoreError::Invalid("that place isn't on Earth".into()));
        }
        self.set_setting("place", &serde_json::to_string(place).unwrap_or_default())
    }

    pub fn paused_all(&self) -> Result<bool> {
        Ok(self.setting("pause_all")?.as_deref() == Some("on"))
    }

    pub fn set_paused_all(&self, on: bool) -> Result<()> {
        self.set_setting("pause_all", if on { "on" } else { "off" })
    }

    /// The latest time the Hub saw, to notice a clock that went back.
    pub fn last_seen(&self) -> Result<Option<i64>> {
        Ok(self.setting("last_seen")?.and_then(|v| v.parse().ok()))
    }

    pub fn set_last_seen(&self, at: i64) -> Result<()> {
        self.set_setting("last_seen", &at.to_string())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// A new pairing code; any older one stops working.
    pub fn new_code(&self, now: i64) -> Result<String> {
        let code = new_code();
        let db = self.db();
        db.execute("DELETE FROM codes", [])?;
        db.execute(
            "INSERT INTO codes (code, created) VALUES (?1, ?2)",
            params![code, now],
        )?;
        Ok(code)
    }

    /// The pairing code that still works, if any.
    pub fn open_code(&self, now: i64) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT code FROM codes WHERE used = 0 AND created > ?1",
                [now - CODE_LIFE_MS],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Pair with `code`: a new key once, or None for a wrong, used or expired code.
    pub fn pair(&self, code: &str, label: &str, now: i64) -> Result<Option<String>> {
        let db = self.db();
        let n = db.execute(
            "UPDATE codes SET used = 1 WHERE code = ?1 AND used = 0 AND created > ?2",
            params![code, now - CODE_LIFE_MS],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let key = new_key();
        let label: String = label.trim().chars().take(80).collect();
        db.execute(
            "INSERT INTO keys (hash, label, created) VALUES (?1, ?2, ?3)",
            params![
                key_hash(&key),
                if label.is_empty() { "Loma" } else { &label },
                now
            ],
        )?;
        Ok(Some(key))
    }

    /// The id of the paired key, if `key` is one.
    pub fn check_key(&self, key: &str) -> Result<Option<i64>> {
        Ok(self
            .db()
            .query_row(
                "SELECT id FROM keys WHERE hash = ?1",
                [key_hash(key)],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Paired keys: (id, label, created).
    pub fn keys(&self) -> Result<Vec<(i64, String, i64)>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id, label, created FROM keys ORDER BY created")?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn remove_key(&self, id: i64) -> Result<()> {
        self.db().execute("DELETE FROM keys WHERE id = ?1", [id])?;
        Ok(())
    }
}
