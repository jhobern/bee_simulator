//! Where saves live: files on disk natively, the browser's IndexedDB on the
//! web, behind the same three calls so the save code doesn't care which.
//!
//! On the web each save is one IndexedDB record, keyed by its file name and
//! holding the raw save bytes. IndexedDB rather than `localStorage`, whose
//! ~5 MB per site holds only a couple of 1–2 MB saves; IndexedDB gets a share
//! of the disk instead. Its API is asynchronous while the game's save code is
//! not, so [`open`] reads every save into memory before the game starts;
//! reads are then served from memory, and writes update memory at once and
//! reach the disk a moment later. A write the browser refuses (e.g. the disk
//! is full) is reported afterwards, through [`take_failure`].

use std::io;
use std::path::Path;

#[cfg(not(target_arch = "wasm32"))]
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::write(path, bytes)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn remove(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

/// Ask the browser to keep saves even when it is short of space. A no-op
/// natively. Only call it from something the player did (a save they asked
/// for): Firefox shows a permission prompt, and may not if no click led to it.
#[cfg(not(target_arch = "wasm32"))]
pub fn ask_to_keep_saves() {}

/// A save that failed after [`write`] had already returned, to tell the
/// player about. Never anything natively, where writes finish before returning.
#[cfg(not(target_arch = "wasm32"))]
pub fn take_failure() -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
pub use web::*;

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use js_sys::{Array, Promise, Uint8Array};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{IdbDatabase, IdbRequest, IdbTransaction, IdbTransactionMode};

    const DB_NAME: &str = "bee_simulator";
    const STORE: &str = "saves";

    thread_local! {
        static DB: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) };
        static SAVES: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
        static FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
    }
    static PENDING: AtomicUsize = AtomicUsize::new(0);

    fn key(path: &Path) -> String {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    fn log(msg: &str) {
        web_sys::console::warn_1(&msg.into());
    }

    /// Resolves once `req` succeeds, failing if it errors.
    fn request_done(req: &IdbRequest) -> JsFuture {
        let req = req.clone();
        JsFuture::from(Promise::new(&mut |resolve, reject| {
            req.set_onsuccess(Some(&resolve));
            req.set_onerror(Some(&reject));
        }))
    }

    /// Resolves once `tx` commits, failing if it aborts (as when the browser
    /// is out of space).
    fn transaction_done(tx: &IdbTransaction) -> JsFuture {
        let tx = tx.clone();
        JsFuture::from(Promise::new(&mut |resolve, reject| {
            tx.set_oncomplete(Some(&resolve));
            tx.set_onabort(Some(&reject));
        }))
    }

    /// Open the save database and read every save into memory. Await this
    /// before the game starts. If the browser won't open it (storage disabled,
    /// say), the game still runs, but saving reports an error.
    pub async fn open() {
        match load_all().await {
            Ok((db, saves)) => {
                DB.with(|d| *d.borrow_mut() = Some(db));
                SAVES.with(|s| *s.borrow_mut() = saves);
            }
            Err(e) => log(&format!("Saves are unavailable in this browser: {e:?}")),
        }
    }

    async fn load_all() -> Result<(IdbDatabase, HashMap<String, Vec<u8>>), JsValue> {
        let factory = web_sys::window()
            .ok_or("no window")?
            .indexed_db()?
            .ok_or("no IndexedDB")?;
        let open = factory.open_with_u32(DB_NAME, 1)?;
        let upgrade_req = open.clone();
        let upgrade = Closure::<dyn FnMut()>::new(move || {
            if let Ok(db) = upgrade_req
                .result()
                .and_then(|r| r.dyn_into::<IdbDatabase>())
                && !db.object_store_names().contains(STORE)
                && let Err(e) = db.create_object_store(STORE)
            {
                log(&format!("Couldn't set up save storage: {e:?}"));
            }
        });
        open.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
        request_done(&open).await?;
        open.set_onupgradeneeded(None);
        let db: IdbDatabase = open.result()?.dyn_into()?;

        let tx = db.transaction_with_str(STORE)?;
        let store = tx.object_store(STORE)?;
        let keys = store.get_all_keys()?;
        let values = store.get_all()?;
        transaction_done(&tx).await?;
        let keys: Array = keys.result()?.dyn_into()?;
        let values: Array = values.result()?.dyn_into()?;
        let saves = keys
            .iter()
            .zip(values.iter())
            .filter_map(|(k, v)| Some((k.as_string()?, Uint8Array::new(&v).to_vec())))
            .collect();
        Ok((db, saves))
    }

    fn database() -> io::Result<IdbDatabase> {
        DB.with(|d| d.borrow().clone())
            .ok_or_else(|| io::Error::other("this browser isn't letting the game store saves"))
    }

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        SAVES
            .with(|s| s.borrow().get(&key(path)).cloned())
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let key = key(path);
        let value = Uint8Array::from(bytes);
        commit(|store| store.put_with_key(&value, &JsValue::from_str(&key)))?;
        SAVES.with(|s| s.borrow_mut().insert(key, bytes.to_vec()));
        Ok(())
    }

    pub fn remove(path: &Path) -> io::Result<()> {
        let key = key(path);
        if SAVES.with(|s| !s.borrow().contains_key(&key)) {
            return Err(io::ErrorKind::NotFound.into());
        }
        commit(|store| store.delete(&JsValue::from_str(&key)))?;
        SAVES.with(|s| s.borrow_mut().remove(&key));
        Ok(())
    }

    /// Start a read-write transaction doing `op`, and watch it finish in the
    /// background.
    fn commit(
        op: impl FnOnce(&web_sys::IdbObjectStore) -> Result<IdbRequest, JsValue>,
    ) -> io::Result<()> {
        let db = database()?;
        let started = db
            .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)
            .and_then(|tx| {
                op(&tx.object_store(STORE)?)?;
                Ok(tx)
            });
        let tx = started.map_err(|e| io::Error::other(format!("couldn't save: {e:?}")))?;
        PENDING.fetch_add(1, Ordering::Relaxed);
        wasm_bindgen_futures::spawn_local(async move {
            if transaction_done(&tx).await.is_err() {
                let why = match tx.error() {
                    Some(e) if e.name() == "QuotaExceededError" => {
                        "the browser is out of space for saves".to_string()
                    }
                    Some(e) => e.message(),
                    None => "the browser refused it".to_string(),
                };
                log(&format!("Save failed: {why}"));
                FAILURE.with(|f| *f.borrow_mut() = Some(format!("Save failed: {why}")));
            }
            PENDING.fetch_sub(1, Ordering::Relaxed);
        });
        Ok(())
    }

    /// Whether a save is still on its way to the disk, so leaving the page now
    /// could lose it.
    pub fn writes_pending() -> bool {
        PENDING.load(Ordering::Relaxed) > 0
    }

    /// See the native [`take_failure`](super::take_failure).
    pub fn take_failure() -> Option<String> {
        FAILURE.with(|f| f.borrow_mut().take())
    }

    /// See the native [`ask_to_keep_saves`](super::ask_to_keep_saves). Asks at
    /// most once a session, and not at all if storage is already persistent.
    pub fn ask_to_keep_saves() {
        static ASKED: AtomicBool = AtomicBool::new(false);
        if ASKED.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(manager) = web_sys::window().map(|w| w.navigator().storage()) else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(persisted) = manager.persisted() else {
                return;
            };
            let already = JsFuture::from(persisted)
                .await
                .is_ok_and(|v| v.as_bool() == Some(true));
            if !already && let Ok(asked) = manager.persist() {
                let _ = JsFuture::from(asked).await;
            }
        });
    }
}
