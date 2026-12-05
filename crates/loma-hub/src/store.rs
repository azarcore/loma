//! Everything the Hub keeps, in one SQLite file: devices, readings, settings,
//! the open pairing code and paired keys.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::pairing::{CODE_LIFE_MS, key_hash, new_code, new_key};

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
}

impl ReadingKind {
    pub const ALL: [ReadingKind; 6] = [
        ReadingKind::Moisture,
        ReadingKind::Temperature,
        ReadingKind::Humidity,
        ReadingKind::Light,
        ReadingKind::Rain,
        ReadingKind::Battery,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ReadingKind::Moisture => "moisture",
            ReadingKind::Temperature => "temperature",
            ReadingKind::Humidity => "humidity",
            ReadingKind::Light => "light",
            ReadingKind::Rain => "rain",
            ReadingKind::Battery => "battery",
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
CREATE TABLE IF NOT EXISTS keys (
    id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, label TEXT NOT NULL, created INTEGER NOT NULL);
";

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        Store::with(Connection::open(path)?)
    }

    pub fn memory() -> Result<Store> {
        Store::with(Connection::open_in_memory()?)
    }

    fn with(c: Connection) -> Result<Store> {
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        c.execute_batch(SCHEMA)?;
        Ok(Store { db: Mutex::new(c) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A device announced itself: new ones start as New; a name the person
    /// changed is kept.
    pub fn announce(&self, id: &str, a: Announce, now: i64) -> Result<()> {
        let readings = serde_json::to_string(&a.readings).unwrap_or_else(|_| "[]".into());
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
            out.push(Device {
                id,
                name,
                model,
                brand,
                readings: serde_json::from_str(&readings).unwrap_or_default(),
                state: DeviceState::parse(&state),
                last,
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

    /// Drop readings older than a year; how many went.
    pub fn prune(&self, now: i64) -> Result<usize> {
        Ok(self
            .db()
            .execute("DELETE FROM readings WHERE at < ?1", [now - KEEP_MS])?)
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
