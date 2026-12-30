//! Designs kept in the browser's IndexedDB.
//! One record per design: `{ id, name, modified, json }`, where `json` is exactly
//! what a `.loma.json` file contains (so loading always goes through migrations).

use idb::{Database, DatabaseEvent, Factory, KeyPath, ObjectStoreParams, TransactionMode};
use loma_core::io;
use loma_core::model::{Document, PlantDef};
use loma_editor::library::{Replace, may_replace};
use serde::{Deserialize, Serialize};
use wasm_bindgen::{JsCast, JsValue};

const DB_NAME: &str = "loma";
/// 1: designs. 2: adds the images store (traced photos). 3: adds the plants
/// store (the person's own plants). 4: nothing new, but designs carry stamps
/// from here on, so tabs on an older version, which don't check them, must let go.
const DB_VERSION: u32 = 4;
const STORE: &str = "designs";
const IMAGES: &str = "images";
const PLANTS: &str = "plants";

#[derive(Debug, Clone, PartialEq)]
pub enum StorageError {
    /// Storage can't be used here (private window, blocked site data, …).
    Unavailable(String),
    /// The browser refused because storage is full.
    Quota,
    /// Another tab changed the design since this one read it. Nothing was written.
    Changed,
    /// Another tab deleted it. Nothing was written.
    Deleted,
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredDesign {
    pub id: String,
    pub name: String,
    pub modified: i64,
    pub json: String,
    /// Which save this is (see `may_replace`); empty on designs stored by
    /// older versions.
    #[serde(default)]
    pub stamp: String,
}

#[derive(Clone)]
pub struct Store {
    db: std::rc::Rc<Database>,
    /// Starts the stamp of everything this tab stores.
    tab: std::rc::Rc<str>,
}

fn classify(e: idb::Error) -> StorageError {
    let text = e.to_string();
    if text.contains("QuotaExceeded") {
        StorageError::Quota
    } else {
        StorageError::Other(text)
    }
}

/// Open (and on first use create) the designs database. `on_blocked` runs if
/// an older tab still holds the database open while it needs upgrading;
/// `on_newer` runs (after this tab lets go of it) when a newer version is
/// opened elsewhere.
pub async fn open(
    on_blocked: impl FnOnce() + 'static,
    on_newer: impl FnOnce() + 'static,
) -> Result<Store, StorageError> {
    let factory = Factory::new().map_err(|e| StorageError::Unavailable(e.to_string()))?;
    let mut request = factory
        .open(DB_NAME, Some(DB_VERSION))
        .map_err(|e| StorageError::Unavailable(e.to_string()))?;
    request.on_blocked(move |_| on_blocked());
    request.on_upgrade_needed(|event| {
        let Ok(db) = event.database() else { return };
        let names = db.store_names();
        if !names.iter().any(|n| n == STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("id")));
            let _ = db.create_object_store(STORE, params);
        }
        if !names.iter().any(|n| n == IMAGES) {
            // keys are given explicitly (the image_ref)
            let _ = db.create_object_store(IMAGES, ObjectStoreParams::new());
        }
        if !names.iter().any(|n| n == PLANTS) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("id")));
            let _ = db.create_object_store(PLANTS, params);
        }
    });
    let mut db = request
        .await
        .map_err(|e| StorageError::Unavailable(e.to_string()))?;
    // a newer version wants to upgrade: let go so it isn't blocked
    db.on_version_change(move |event: web_sys::Event| {
        if let Some(target) = event.target()
            && let Ok(close) = js_sys::Reflect::get(&target, &JsValue::from_str("close"))
            && let Ok(close) = close.dyn_into::<js_sys::Function>()
        {
            let _ = close.call0(&target);
        }
        on_newer();
    });
    Ok(Store {
        db: std::rc::Rc::new(db),
        tab: format!("{}:", uuid::Uuid::new_v4()).into(),
    })
}

impl Store {
    /// Save a design and return its new stamp. `known` is the stamp it had when
    /// this tab last read or wrote it, None for one this tab never saw stored.
    /// A version from another tab is never replaced: the check and the write
    /// are one transaction.
    pub async fn put(&self, doc: &Document, known: Option<&str>) -> Result<String, StorageError> {
        self.write(doc, |stored| may_replace(stored, known, &self.tab))
            .await
    }

    /// Store a design that isn't here yet, and return its stamp. `Changed` if
    /// one with its id is.
    pub async fn put_new(&self, doc: &Document) -> Result<String, StorageError> {
        self.write(doc, |stored| match stored {
            None => Replace::Yes,
            Some(_) => Replace::Changed,
        })
        .await
    }

    /// Save a design if `may` agrees, given the stamp of the one stored now.
    async fn write(
        &self,
        doc: &Document,
        may: impl Fn(Option<&str>) -> Replace,
    ) -> Result<String, StorageError> {
        let json = io::to_json(doc).map_err(|e| StorageError::Other(e.to_string()))?;
        let record = StoredDesign {
            id: doc.id.to_string(),
            name: doc.name.clone(),
            modified: doc.modified,
            json,
            stamp: format!("{}{}", self.tab, uuid::Uuid::new_v4()),
        };
        let value = serde_wasm_bindgen::to_value(&record)
            .map_err(|e| StorageError::Other(e.to_string()))?;
        let tx = self
            .db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(STORE).map_err(classify)?;
        let there: Option<JsValue> = store
            .get(JsValue::from_str(&record.id))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        let stamp = there.map(|v| {
            js_sys::Reflect::get(&v, &JsValue::from_str("stamp"))
                .ok()
                .and_then(|s| s.as_string())
                .unwrap_or_default()
        });
        match may(stamp.as_deref()) {
            Replace::Yes => {}
            Replace::Changed => return Err(StorageError::Changed),
            Replace::Deleted => return Err(StorageError::Deleted),
        }
        store
            .put(&value, None)
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(record.stamp)
    }

    pub async fn get(&self, id: &str) -> Result<Option<StoredDesign>, StorageError> {
        let tx = self
            .db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(classify)?;
        let store = tx.object_store(STORE).map_err(classify)?;
        let value: Option<JsValue> = store
            .get(JsValue::from_str(id))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        Ok(value.and_then(|v| serde_wasm_bindgen::from_value(v).ok()))
    }

    /// Every stored design, most recently modified first. Unreadable records are skipped.
    pub async fn list(&self) -> Result<Vec<StoredDesign>, StorageError> {
        let tx = self
            .db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(classify)?;
        let store = tx.object_store(STORE).map_err(classify)?;
        let values: Vec<JsValue> = store
            .get_all(None, None)
            .map_err(classify)?
            .await
            .map_err(classify)?;
        let mut designs: Vec<StoredDesign> = values
            .into_iter()
            .filter_map(|v| serde_wasm_bindgen::from_value(v).ok())
            .collect();
        designs.sort_by_key(|d| std::cmp::Reverse(d.modified));
        Ok(designs)
    }

    pub async fn delete(&self, id: &str) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(STORE).map_err(classify)?;
        store
            .delete(JsValue::from_str(id))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(())
    }

    /// Save (insert or replace) one of the person's own plants.
    pub async fn put_plant(&self, plant: &PlantDef) -> Result<(), StorageError> {
        let value =
            serde_wasm_bindgen::to_value(plant).map_err(|e| StorageError::Other(e.to_string()))?;
        let tx = self
            .db
            .transaction(&[PLANTS], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(PLANTS).map_err(classify)?;
        store
            .put(&value, None)
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(())
    }

    /// The person's own plants, by name. Unreadable records are skipped.
    pub async fn list_plants(&self) -> Result<Vec<PlantDef>, StorageError> {
        let tx = self
            .db
            .transaction(&[PLANTS], TransactionMode::ReadOnly)
            .map_err(classify)?;
        let store = tx.object_store(PLANTS).map_err(classify)?;
        let values: Vec<JsValue> = store
            .get_all(None, None)
            .map_err(classify)?
            .await
            .map_err(classify)?;
        let mut plants: Vec<PlantDef> = values
            .into_iter()
            .filter_map(|v| serde_wasm_bindgen::from_value::<PlantDef>(v).ok())
            .filter(|p| p.is_finite() && p.spread > 0.0 && p.height > 0.0)
            .map(|p| PlantDef { custom: true, ..p })
            .collect();
        plants.sort_by_key(|p| p.name.to_lowercase());
        Ok(plants)
    }

    pub async fn delete_plant(&self, id: &str) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[PLANTS], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(PLANTS).map_err(classify)?;
        store
            .delete(JsValue::from_str(id))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(())
    }

    /// Store the bytes of a traced photo under its reference.
    pub async fn put_image(
        &self,
        image_ref: &str,
        blob: &web_sys::Blob,
    ) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[IMAGES], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(IMAGES).map_err(classify)?;
        store
            .put(blob, Some(&JsValue::from_str(image_ref)))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(())
    }

    pub async fn get_image(&self, image_ref: &str) -> Result<Option<web_sys::Blob>, StorageError> {
        use wasm_bindgen::JsCast;
        let tx = self
            .db
            .transaction(&[IMAGES], TransactionMode::ReadOnly)
            .map_err(classify)?;
        let store = tx.object_store(IMAGES).map_err(classify)?;
        let value: Option<JsValue> = store
            .get(JsValue::from_str(image_ref))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        Ok(value.and_then(|v| v.dyn_into::<web_sys::Blob>().ok()))
    }

    /// The references of every stored image (traced photos and plant photos).
    pub async fn list_image_keys(&self) -> Result<Vec<String>, StorageError> {
        let tx = self
            .db
            .transaction(&[IMAGES], TransactionMode::ReadOnly)
            .map_err(classify)?;
        let store = tx.object_store(IMAGES).map_err(classify)?;
        let keys: Vec<JsValue> = store
            .get_all_keys(None, None)
            .map_err(classify)?
            .await
            .map_err(classify)?;
        Ok(keys.into_iter().filter_map(|k| k.as_string()).collect())
    }

    pub async fn delete_image(&self, image_ref: &str) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[IMAGES], TransactionMode::ReadWrite)
            .map_err(classify)?;
        let store = tx.object_store(IMAGES).map_err(classify)?;
        store
            .delete(JsValue::from_str(image_ref))
            .map_err(classify)?
            .await
            .map_err(classify)?;
        tx.commit().map_err(classify)?.await.map_err(classify)?;
        Ok(())
    }
}
