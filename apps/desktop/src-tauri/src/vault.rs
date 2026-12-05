//! FlowShip's secrets in the system keychain (idea 2). Owner: builder-shell.
//!
//! Contract (docs/flow-upgrade/contracts.md): every secret FlowShip keeps
//! (provider keys, the account's session token) is read and written here and
//! nowhere else. Names: `provider:<id>` for a provider's key, `account:session`
//! for the account. Values never reach the webview, a log, or an error.
//!
//! Why one item, read once (macOS): the keychain ties each item to the build
//! that made it (its partition list holds that build's code hash when the app
//! has no Apple team ID) and asks for the password when another build reads
//! it. FlowShip used to keep one item per provider and read it on every plan
//! and task, so the password was asked again and again. Now every secret lives
//! in one item ("FlowShip", "secrets"), read once per launch, at launch when
//! keys are saved (`open_at_launch`), and kept in memory. With a self-signed
//! certificate macOS still asks once per new build; only a Developer ID
//! makes updates silent.
//!
//! How many times macOS asks (the owner's rule: once, not again and again):
//! - A build that reads an item another build made is asked once. It then makes
//!   the item its own (`take_over`), so the same build is never asked again,
//!   also when the person chose "Allow" and not "Always Allow".
//! - An old per-provider item is read once and removed without being read
//!   again (`delete_without_reading`): the removal never asks.
//! - Only old items of keys the database lists are moved in (`only_saved`).
//!   An old item nobody uses any more is left alone and never asked for.
//!
//! Rules that keep a key from ever being lost:
//! - Keys saved by earlier builds ("FlowShip Code", one item per provider)
//!   move in, and an old item is deleted only after its key was read back
//!   from the vault item. An old item that cannot be read (the user said
//!   Deny) stays where it is and is not asked for again at launch: it is
//!   `held`, Settings says so in one line, and "Try again" asks once more
//!   (`retry_held`). Removing or replacing that key in FlowShip forgets the
//!   old item.
//! - Content that cannot be read is an error that changes nothing; it is
//!   never taken for an empty vault, so a save cannot overwrite every key.
//!   Valid JSON of another shape (a missing field, a newer version) is
//!   content that cannot be read.
//! - A save holds the vault from the read to the end of the keychain write,
//!   so two saves at the same time cannot lose one of them.
//! - `missing` says which saved keys the vault does not have, for the UI.
//!
//! Windows keeps the same one item as a file, `%LOCALAPPDATA%\FlowShip\secrets.vault`, protected
//! for the current Windows user with the data protection API (W24, builder-windows: `sealed` for
//! the file, `platform/windows/dpapi.rs` for the protection). It holds the same JSON as the Mac's
//! item, has no size limit (one Credential Manager entry holds at most 2,560 bytes), never roams,
//! and never prompts. Keys an earlier build kept one per provider in Credential Manager move in
//! by the same rules as on the Mac.
//!
//! The keychain sits behind `Store`. In test builds the real keychain store
//! does not exist, so no test can reach the owner's keychain.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

/// The Windows vault file: its format and its one-step write (standard library only; tested here too).
#[cfg(any(test, windows))]
#[path = "platform/windows/sealed.rs"]
pub(crate) mod sealed;

/// The one keychain item (macOS): service and account.
#[cfg_attr(any(test, windows), allow(dead_code))]
pub const SERVICE: &str = "FlowShip";
#[cfg_attr(any(test, windows), allow(dead_code))]
pub const ACCOUNT: &str = "secrets";
/// Where builds before the vault kept provider keys, one item per provider id.
#[cfg_attr(test, allow(dead_code))]
pub const LEGACY_SERVICE: &str = "FlowShip Code";

/// The vault's format. A vault with a higher version was written by a newer
/// FlowShip and is never read or written by this one.
pub const VERSION: u32 = 1;

/// What the vault holds: the secrets by name, and the old per-provider items
/// that still have to move in. `version` and `secrets` must be there: a vault
/// that lacks one is not read, so it is never taken for an empty one.
/// `pending` may be missing only in a version 1 item (the first build of the
/// vault wrote none, see `parse`), `held` in any (builds before it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub version: u32,
    pub secrets: BTreeMap<String, String>,
    /// Old per-provider items still to move in.
    pub pending: BTreeSet<String>,
    /// Of `pending`, the items the keychain refused (a Deny): not asked for at
    /// launch again, only when the user chooses "Try again" in Settings. May be
    /// missing (builds before it): then nothing is held, which loses nothing.
    #[serde(default)]
    pub held: BTreeSet<String>,
}

impl Default for Content {
    fn default() -> Self {
        Content { version: VERSION, secrets: BTreeMap::new(), pending: BTreeSet::new(), held: BTreeSet::new() }
    }
}

/// Where secrets are kept. Small on purpose: a store reads everything once
/// and writes after each change.
pub trait Store: Send + Sync {
    /// Everything saved, or None when nothing was ever saved. Content that
    /// cannot be read is an error, never an empty vault.
    fn read_all(&self) -> Result<Option<Content>, String>;
    /// Saves `content` after a change to `name` (a store may write only that name).
    fn write(&self, name: &str, content: &Content) -> Result<(), String>;
    /// A key saved by an earlier build under `LEGACY_SERVICE`.
    fn legacy_read(&self, provider_id: &str) -> Result<Option<String>, String>;
    /// Removes an earlier build's item. A missing item is not an error.
    fn legacy_remove(&self, provider_id: &str) -> Result<(), String>;
    /// Called once per launch with what was just read from an item that existed: a store whose item
    /// another build made takes it over here, so this build is not asked again. Never fails the read.
    fn adopt(&self, _content: &Content) {}
}

enum Cache {
    /// Not read yet this launch.
    Unread,
    Open(Content),
    /// The keychain refused (Deny, locked) or the content could not be read.
    /// Not asked again until the next launch, and nothing is written.
    Refused(String),
}

pub struct Vault<S: Store> {
    store: S,
    /// Provider ids whose earlier per-provider items move in.
    legacy: Vec<String>,
    /// Of `legacy`, the only ids a new vault asks the keychain for: the keys the database lists.
    /// None until the app says (`only_saved`): then every one of `legacy`.
    only: Mutex<Option<BTreeSet<String>>>,
    cache: Mutex<Cache>,
}

/// The vault name of a provider's key.
pub fn provider(id: &str) -> String {
    format!("provider:{id}")
}

impl<S: Store> Vault<S> {
    pub fn new(store: S, legacy: &[&str]) -> Self {
        Vault { store, legacy: legacy.iter().map(|s| s.to_string()).collect(), only: Mutex::new(None), cache: Mutex::new(Cache::Unread) }
    }

    /// The keys the database lists as saved. A vault that does not exist yet asks the keychain only
    /// for the old items of these, so an old item of a key nobody uses any more never causes a
    /// question. Call it before the vault is first opened; it changes nothing for a vault that exists.
    pub fn only_saved(&self, saved: &[String]) {
        *self.only.lock().unwrap_or_else(|e| e.into_inner()) = Some(saved.iter().cloned().collect());
    }

    /// The old items a new vault waits for.
    fn first_pending(&self) -> BTreeSet<String> {
        let only = self.only.lock().unwrap_or_else(|e| e.into_inner());
        self.legacy.iter().filter(|id| only.as_ref().is_none_or(|saved| saved.contains(*id))).cloned().collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens the vault under the lock: reads it once and moves old items in.
    fn open<'a>(&self, cache: &'a mut Cache) -> Result<&'a mut Content, String> {
        if let Cache::Unread = cache {
            *cache = match self.load() {
                Ok(content) => Cache::Open(content),
                Err(e) => Cache::Refused(e),
            };
        }
        match cache {
            Cache::Open(content) => Ok(content),
            Cache::Refused(e) => Err(e.clone()),
            Cache::Unread => Err("The vault could not be opened.".into()),
        }
    }

    fn load(&self) -> Result<Content, String> {
        let (mut content, existed) = match self.store.read_all()? {
            Some(c) => {
                self.store.adopt(&c);
                (c, true)
            }
            None => (Content { pending: self.first_pending(), ..Content::default() }, false),
        };
        self.migrate(&mut content, existed, false)?;
        Ok(content)
    }

    /// Moves old per-provider items in. An item is deleted only after its key
    /// was read back from the vault; one the keychain refuses stays pending and
    /// becomes held, so later launches do not ask for it. `retry` asks for the
    /// held ones too (the user chose "Try again").
    fn migrate(&self, content: &mut Content, existed: bool, retry: bool) -> Result<(), String> {
        let asked: Vec<String> = content.pending.iter().filter(|id| retry || !content.held.contains(*id)).cloned().collect();
        if asked.is_empty() {
            return Ok(());
        }
        let before = content.clone();
        let mut moved = Vec::new();
        for id in &asked {
            match self.store.legacy_read(id) {
                Ok(Some(key)) => {
                    // A key saved in the vault since then wins over the old one.
                    content.secrets.entry(provider(id)).or_insert(key);
                    content.held.remove(id);
                    moved.push(id.clone());
                }
                Ok(None) => {
                    content.pending.remove(id);
                    content.held.remove(id);
                }
                Err(_) => {
                    log::warn!("an earlier key could not be read; it stays where it is until the user tries again in Settings");
                    content.held.insert(id.clone());
                }
            }
        }
        let changed = !moved.is_empty() || content.held != before.held || (existed && content.pending != before.pending);
        if !changed {
            return Ok(());
        }
        for id in &moved {
            content.pending.remove(id);
        }
        // Keep the old items until the move is confirmed: a failed write leaves them pending.
        let mut written = content.clone();
        written.pending.extend(moved.iter().cloned());
        let last = moved.last().map(|id| provider(id)).unwrap_or_default();
        self.store.write(&last, &written)?;
        let confirmed = self.store.read_all().ok().flatten().unwrap_or_default();
        let mut kept = Vec::new();
        for id in &moved {
            let name = provider(id);
            if confirmed.secrets.contains_key(&name) && confirmed.secrets.get(&name) == content.secrets.get(&name) {
                if let Err(e) = self.store.legacy_remove(id) {
                    log::warn!("an earlier key item could not be removed: {e}");
                    kept.push(id.clone());
                }
            } else {
                kept.push(id.clone());
            }
        }
        content.pending.extend(kept.iter().cloned());
        if content.pending != written.pending {
            self.store.write(&last, content)?;
        }
        if !moved.is_empty() {
            log::info!("moved {} saved key(s) into the vault", moved.len() - kept.len());
        }
        Ok(())
    }

    /// Opens the vault now (the one read of this launch). Returns whether it opened.
    pub fn open_now(&self) -> Result<(), String> {
        let mut cache = self.lock();
        self.open(&mut cache).map(|_| ())
    }

    pub fn is_open(&self) -> bool {
        matches!(*self.lock(), Cache::Open(_))
    }

    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        let mut cache = self.lock();
        Ok(self.open(&mut cache)?.secrets.get(name).cloned())
    }

    /// Saves a secret. The lock is held through the keychain write. A new key
    /// for a provider also ends the wait for that provider's old item.
    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let mut cache = self.lock();
        let content = self.open(&mut cache)?;
        let mut next = content.clone();
        next.secrets.insert(name.to_string(), value.to_string());
        forget_old_item(&mut next, name);
        self.store.write(name, &next)?;
        *content = next;
        Ok(())
    }

    /// Removes a secret. Removing a provider's key in FlowShip also forgets
    /// its old item, so it is never asked for or moved in again.
    pub fn remove(&self, name: &str) -> Result<(), String> {
        let mut cache = self.lock();
        let content = self.open(&mut cache)?;
        let mut next = content.clone();
        next.secrets.remove(name);
        forget_old_item(&mut next, name);
        if next == *content {
            return Ok(());
        }
        self.store.write(name, &next)?;
        *content = next;
        Ok(())
    }

    /// Of these names, the ones the open vault does not hold. Never reads the
    /// keychain: before the vault is open it says nothing.
    pub fn missing(&self, names: &[String]) -> Option<Vec<String>> {
        match &*self.lock() {
            Cache::Open(content) => Some(names.iter().filter(|n| !content.secrets.contains_key(*n)).cloned().collect()),
            _ => None,
        }
    }

    /// Provider ids of old items the keychain refused, for the line in
    /// Settings. Never reads the keychain: before the vault is open it says nothing.
    pub fn held(&self) -> Option<Vec<String>> {
        match &*self.lock() {
            Cache::Open(content) => Some(content.held.iter().cloned().collect()),
            _ => None,
        }
    }

    /// "Try again" in Settings: asks the keychain once more for the held old
    /// items and moves in the ones it gives. Returns the ones still held.
    pub fn retry_held(&self) -> Result<Vec<String>, String> {
        let mut cache = self.lock();
        let content = self.open(&mut cache)?;
        if content.held.is_empty() {
            return Ok(Vec::new());
        }
        let mut next = content.clone();
        self.migrate(&mut next, true, true)?;
        *content = next;
        Ok(content.held.iter().cloned().collect())
    }

    /// The secret under `name` as the vault is open this launch, made with `make` and saved the first time the open vault
    /// lacks it (one keychain write, no read). Never reads the keychain: before the vault is open it says nothing, so it
    /// can never cause a prompt or a second read in a launch. Never waits either: while the vault is busy (being opened,
    /// perhaps behind a keychain prompt or a locked keychain's password, or being written) it says nothing, as if it
    /// were not open. `make` is None to only read: no keychain write either (for answers on the dictation path).
    pub fn open_secret(&self, name: &str, make: Option<&dyn Fn() -> String>) -> Option<String> {
        let mut cache = match self.cache.try_lock() {
            Ok(cache) => cache,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        self.secret_in(&mut cache, name, make)
    }

    /// `open_secret` that waits for the lock: only for the tests' shared stand-in, which no prompt ever holds.
    #[cfg(test)]
    fn open_secret_waiting(&self, name: &str, make: Option<&dyn Fn() -> String>) -> Option<String> {
        let mut cache = self.lock();
        self.secret_in(&mut cache, name, make)
    }

    fn secret_in(&self, cache: &mut Cache, name: &str, make: Option<&dyn Fn() -> String>) -> Option<String> {
        let Cache::Open(content) = cache else { return None };
        if let Some(value) = content.secrets.get(name) {
            return Some(value.clone());
        }
        let make = make?;
        let mut next = content.clone();
        let value = make();
        next.secrets.insert(name.to_string(), value.clone());
        self.store.write(name, &next).ok()?;
        *content = next;
        Some(value)
    }

    #[cfg(test)]
    pub fn names(&self) -> Result<Vec<String>, String> {
        let mut cache = self.lock();
        Ok(self.open(&mut cache)?.secrets.keys().cloned().collect())
    }
}

/// A provider's old item is no longer waited for once its key is saved or removed in FlowShip.
fn forget_old_item(content: &mut Content, name: &str) {
    if let Some(id) = name.strip_prefix("provider:") {
        content.pending.remove(id);
        content.held.remove(id);
    }
}

/// Reads the vault item's text. Text that is not a vault this build knows
/// (not JSON, another shape, a missing field, a newer version) is an error,
/// never an empty vault.
///
/// One older shape is read: the first build of the vault wrote version 1
/// items as `{"version":1,"secrets":{...}}`, before `pending` existed. Its
/// old per-provider items had already moved in, so a missing `pending` in a
/// version 1 item means none are waiting. Refusing it would leave every key
/// unusable and block saving.
pub fn parse(raw: &str) -> Result<Content, String> {
    let unreadable = || "FlowShip's keys in the keychain could not be read. Nothing was changed.".to_string();
    let mut value: serde_json::Value = serde_json::from_str(raw).map_err(|_| unreadable())?;
    let version = value.get("version").and_then(serde_json::Value::as_u64).ok_or_else(unreadable)?;
    if version > u64::from(VERSION) {
        return Err("FlowShip's keys in the keychain were saved by a newer FlowShip. Update FlowShip to use them. Nothing was changed.".into());
    }
    if version == 0 {
        return Err(unreadable());
    }
    if version == 1
        && let Some(item) = value.as_object_mut()
        && item.get("secrets").is_some_and(serde_json::Value::is_object)
        && !item.contains_key("pending")
    {
        item.insert("pending".into(), serde_json::json!([]));
    }
    serde_json::from_value::<Content>(value).map_err(|_| unreadable())
}

fn render(content: &Content) -> String {
    serde_json::to_string(content).unwrap_or_default()
}

/* -------------------------------------------------------- the Windows file */

/// A parse error in Windows words: the vault there is a file on this PC, not a keychain.
#[cfg(any(test, windows))]
fn on_this_pc(error: String) -> String {
    error.replace("in the keychain", "on this PC")
}

/// Reads the vault from its Windows file. No file is no vault yet; anything that cannot be opened or read
/// is an error, never an empty vault.
#[cfg(any(test, windows))]
fn read_sealed<P: sealed::Protect>(file: &sealed::SealedFile<P>) -> Result<Option<Content>, String> {
    let Some(plain) = file.read()? else { return Ok(None) };
    let text = String::from_utf8(plain).map_err(|_| on_this_pc(parse("").unwrap_err()))?;
    parse(&text).map(Some).map_err(on_this_pc)
}

/// Writes the whole vault to its Windows file, in one step.
#[cfg(any(test, windows))]
fn write_sealed<P: sealed::Protect>(file: &sealed::SealedFile<P>, content: &Content) -> Result<(), String> {
    file.write(render(content).as_bytes())
}

/* ------------------------------------------------------------ the keychain */

/// FlowShip's keychain items by account name (all under `SERVICE`). Behind a trait so the steps that
/// take an item over are tested without a keychain.
#[cfg_attr(windows, allow(dead_code))]
pub trait Items {
    fn read(&self, account: &str) -> Result<Option<Vec<u8>>, String>;
    /// Creates the item, or replaces what it holds.
    fn write(&self, account: &str, bytes: &[u8]) -> Result<(), String>;
    /// Deletes the item without reading it, so the system never asks. A missing item is not an error.
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The copy a take-over keeps while it replaces the item.
#[cfg_attr(windows, allow(dead_code))]
pub const MOVING: &str = "secrets.moving";

/// The vault's bytes: the item, or the copy an interrupted take-over left.
#[cfg_attr(windows, allow(dead_code))]
pub fn read_item<I: Items>(items: &I) -> Result<Option<Vec<u8>>, String> {
    match items.read(ACCOUNT)? {
        Some(bytes) => Ok(Some(bytes)),
        None => items.read(MOVING),
    }
}

/// Makes the vault item this build's own. macOS ties an item to the build that made it and asks
/// when another build reads it, at every launch if the person answers "Allow" and not "Always
/// Allow". After one successful read this replaces the item with one this build made: a copy first,
/// then the old item is deleted without being read, then the new one is written and read back, then
/// the copy goes. At every moment the item or the copy holds the keys, so a crash loses nothing
/// (`read_item` finds the copy).
#[cfg_attr(windows, allow(dead_code))]
pub fn take_over<I: Items>(items: &I, bytes: &[u8]) -> Result<(), String> {
    items.write(MOVING, bytes)?;
    if items.read(MOVING)?.as_deref() != Some(bytes) {
        return Err("the copy could not be read back; the item was left as it is".into());
    }
    items.delete(ACCOUNT)?;
    items.write(ACCOUNT, bytes)?;
    if items.read(ACCOUNT)?.as_deref() != Some(bytes) {
        return Err("the new item could not be read back; the copy is kept".into());
    }
    items.delete(MOVING)
}

/// What names this build: the item is taken over once per build, and a file beside the database
/// remembers for which. Not a secret.
#[cfg(all(not(test), not(windows)))]
static MAKER_FILE: OnceLock<std::path::PathBuf> = OnceLock::new();

#[cfg(all(not(test), not(windows)))]
fn this_build() -> Option<String> {
    let meta = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{} {} {}", env!("CARGO_PKG_VERSION"), meta.len(), modified))
}

/// Deletes a keychain item with the system's own tool, which removes it without reading what it
/// holds. Reading is what makes macOS ask; a removal by the keyring library reads first.
#[cfg(all(not(test), not(windows)))]
fn delete_without_reading(service: &str, account: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let status = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("The keychain tool did not start: {e}"))?;
    // 44: the item is not there.
    if status.success() || status.code() == Some(44) { Ok(()) } else { Err(format!("The keychain did not remove the item ({status}).")) }
}

#[cfg(all(not(test), not(windows)))]
impl Items for Keychain {
    fn read(&self, account: &str) -> Result<Option<Vec<u8>>, String> {
        match entry(SERVICE, account)?.get_secret() {
            Ok(bytes) => Ok(Some(bytes)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("The keychain did not open FlowShip's keys: {e}")),
        }
    }

    fn write(&self, account: &str, bytes: &[u8]) -> Result<(), String> {
        entry(SERVICE, account)?.set_secret(bytes).map_err(|e| format!("The keychain did not save the key: {e}"))
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        delete_without_reading(SERVICE, account)
    }
}

#[cfg(not(test))]
fn entry(service: &str, account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(service, account).map_err(|e| format!("The keychain is not available: {e}"))
}

/// macOS Keychain: one item for everything. Does not exist in test builds.
#[cfg(all(not(test), not(windows)))]
pub struct Keychain;

#[cfg(all(not(test), not(windows)))]
impl Store for Keychain {
    fn read_all(&self) -> Result<Option<Content>, String> {
        match read_item(self)? {
            Some(bytes) => parse(&String::from_utf8_lossy(&bytes)).map(Some),
            None => Ok(None),
        }
    }

    fn write(&self, _name: &str, content: &Content) -> Result<(), String> {
        Items::write(self, ACCOUNT, render(content).as_bytes())
    }

    /// Once per build: the item another build made becomes this build's own, so macOS asked for the
    /// last time until the next update.
    fn adopt(&self, content: &Content) {
        let (Some(file), Some(build)) = (MAKER_FILE.get(), this_build()) else { return };
        if std::fs::read_to_string(file).ok().as_deref().map(str::trim) == Some(build.as_str()) {
            return;
        }
        match take_over(self, render(content).as_bytes()) {
            Ok(()) => {
                if let Err(e) = std::fs::write(file, &build) {
                    log::warn!("the note that the keychain item is this build's own could not be written: {e}");
                }
                log::info!("the keychain item is this build's own now; macOS does not ask again until the next update");
            }
            Err(e) => log::warn!("the keychain item could not be made this build's own: {e}"),
        }
    }

    fn legacy_read(&self, provider_id: &str) -> Result<Option<String>, String> {
        match entry(LEGACY_SERVICE, provider_id)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("{e}")),
        }
    }

    fn legacy_remove(&self, provider_id: &str) -> Result<(), String> {
        delete_without_reading(LEGACY_SERVICE, provider_id)
    }
}

/// Windows: the one item is a file in `%LOCALAPPDATA%\FlowShip`, protected for the current user with the
/// data protection API (W24). Earlier builds kept provider keys one per provider in Credential Manager under
/// "FlowShip Code"; they move in, and go, by the same rules as the Mac's old items. Does not exist in test
/// builds.
#[cfg(all(not(test), windows))]
pub struct Keychain;

#[cfg(all(not(test), windows))]
fn windows_file() -> Result<sealed::SealedFile<crate::platform::windows::dpapi::Dpapi>, String> {
    // LOCALAPPDATA itself, never the data folder of a launch that stayed in the roaming folder.
    let dir = sealed::vault_dir(std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from), crate::brand::app_name())?;
    Ok(sealed::SealedFile::new(&dir, crate::platform::windows::dpapi::Dpapi))
}

#[cfg(all(not(test), windows))]
impl Store for Keychain {
    fn read_all(&self) -> Result<Option<Content>, String> {
        read_sealed(&windows_file()?)
    }

    fn write(&self, _name: &str, content: &Content) -> Result<(), String> {
        write_sealed(&windows_file()?, content)
    }

    fn legacy_read(&self, provider_id: &str) -> Result<Option<String>, String> {
        credential_manager_key(provider_id)
    }

    fn legacy_remove(&self, provider_id: &str) -> Result<(), String> {
        credential_manager_remove(provider_id)
    }
}

/// Windows: a provider key an earlier build kept in Credential Manager ("FlowShip Code", one per provider).
#[cfg(all(not(test), windows))]
fn credential_manager_key(provider_id: &str) -> Result<Option<String>, String> {
    match entry(LEGACY_SERVICE, provider_id)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("{e}")),
    }
}

/// Windows: removes that earlier credential once its key is in the vault file. A missing one is not an error.
#[cfg(all(not(test), windows))]
fn credential_manager_remove(provider_id: &str) -> Result<(), String> {
    match entry(LEGACY_SERVICE, provider_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("{e}")),
    }
}

/// In test builds the vault lives in memory: no test can reach a real keychain. It counts its reads, so a test can say
/// that something never read it. Clones share the same item.
#[cfg(test)]
#[derive(Clone, Default)]
pub struct Memory {
    item: std::sync::Arc<Mutex<Option<Content>>>,
    reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(test)]
impl Memory {
    /// A stand-in whose item already holds `content`, as an earlier launch saved it.
    pub fn holding(content: Content) -> Memory {
        Memory { item: std::sync::Arc::new(Mutex::new(Some(content))), ..Memory::default() }
    }

    /// How many times the item was read.
    pub fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Store for Memory {
    fn read_all(&self) -> Result<Option<Content>, String> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(self.item.lock().unwrap().clone())
    }
    fn write(&self, _name: &str, content: &Content) -> Result<(), String> {
        *self.item.lock().unwrap() = Some(content.clone());
        Ok(())
    }
    fn legacy_read(&self, _provider_id: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn legacy_remove(&self, _provider_id: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(not(test))]
type Shared = Vault<Keychain>;
#[cfg(test)]
type Shared = Vault<Memory>;

fn shared() -> &'static Shared {
    static VAULT: OnceLock<Shared> = OnceLock::new();
    #[cfg(not(test))]
    return VAULT.get_or_init(|| Vault::new(Keychain, crate::keys::KNOWN));
    #[cfg(test)]
    VAULT.get_or_init(|| Vault::new(Memory::default(), crate::keys::KNOWN))
}

/// The secret saved under `name`, if there is one. The first call of a launch
/// reads the keychain; later calls are answered from memory. Blocking: call
/// it off the async workers.
pub fn get(name: &str) -> Result<Option<String>, String> {
    shared().get(name)
}

/// Saves or replaces the secret under `name`.
pub fn set(name: &str, value: &str) -> Result<(), String> {
    shared().set(name, value)
}

/// Removes the secret under `name`. Removing a missing secret is not an error.
pub fn remove(name: &str) -> Result<(), String> {
    shared().remove(name)
}

/// The vault name of the key that signs the record of verified model files (`models.rs`).
pub const MODEL_RECORD_KEY: &str = "models:record-key";

/// The key that signs the record of verified model files, as hex: from the vault as it is already open this launch
/// (opened at launch for saved API keys, or by their first use), made and saved there the first time. Never a keychain
/// read of its own, so never a prompt at launch and never a second read, and never a wait: None until the vault is
/// open, and None while it is busy (being opened behind a keychain prompt, or written), and then `models.rs` hashes
/// the files instead of trusting the record; once it has the key it keeps it for the launch. None on Windows: the
/// record stays unsigned there until the Windows vault is wired to it (a later round; `models.rs` says so). In test
/// builds the vault is the in-memory stand-in, open for every test; no test reaches a keychain. `make`: create it when
/// the open vault lacks it (one keychain write), only where the record is signed, after a hash, never on the
/// dictation path.
pub fn model_record_key(make: bool) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    shared_record_key(make)
}

#[cfg(not(test))]
fn shared_record_key(make: bool) -> Option<String> {
    model_record_key_in(shared(), make)
}

/// In test builds the shared vault is the in-memory stand-in, open and never behind a prompt; tests use it from many
/// threads at once, so they wait their turn for it. The app never waits (`model_record_key_in`; the prompt test in
/// models.rs runs that against a vault held by a prompt).
#[cfg(test)]
fn shared_record_key(make: bool) -> Option<String> {
    let _ = shared().open_now();
    shared().open_secret_waiting(MODEL_RECORD_KEY, if make { Some(&new_record_key) } else { None })
}

fn new_record_key() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// `model_record_key` for a given vault, never waiting: what the app does with its own, and what a test does with a
/// stand-in that is not open (a launch without saved keys) or that a prompt holds.
pub fn model_record_key_in<S: Store>(vault: &Vault<S>, make: bool) -> Option<String> {
    vault.open_secret(MODEL_RECORD_KEY, if make { Some(&new_record_key) } else { None })
}

/// Provider ids the database lists as saved whose keys the vault does not
/// hold (a Deny, a lost item): shown as needing attention. Empty until the
/// vault was opened; never causes a keychain read.
pub fn missing_providers(saved: &[String]) -> Vec<String> {
    let names: Vec<String> = saved.iter().map(|id| provider(id)).collect();
    shared().missing(&names).unwrap_or_default().into_iter().filter_map(|n| n.strip_prefix("provider:").map(str::to_string)).collect()
}

/// Called once when the app starts, before anything opens the vault: the keys the database lists
/// (a new vault moves in only their old items), and the folder that holds the note saying which
/// build the keychain item belongs to. `saved` is None when the database could not be read: then
/// every old item is asked for, as before, so no key is left behind.
pub fn at_startup(saved: Option<&[String]>, data_dir: &std::path::Path) {
    if let Some(saved) = saved {
        shared().only_saved(saved);
    }
    #[cfg(all(not(test), not(windows)))]
    let _ = MAKER_FILE.set(data_dir.join("keychain-item.build"));
    #[cfg(any(test, windows))]
    let _ = data_dir;
}

/// Whether the one keychain item exists, asked without reading it (so without a question).
#[cfg(all(not(test), not(windows)))]
fn item_exists() -> bool {
    use std::process::{Command, Stdio};
    Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(true)
}

#[cfg(any(test, windows))]
fn item_exists() -> bool {
    true
}

/// At launch (and at the end of setup): when keys are saved, reads the vault
/// now, at a moment the user expects, with one line that says why macOS may
/// ask. Nobody without saved keys is ever asked.
pub fn open_at_launch(app: &tauri::AppHandle) {
    use tauri::Manager;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(state) = app.try_state::<crate::state::AppState>() else { return };
        let saved = state.db.keys_list().unwrap_or_default();
        if saved.is_empty() || shared().is_open() {
            return;
        }
        // Keys an older FlowShip saved one by one move in now: macOS asks once for each, this one time.
        let moving = if item_exists() { 0 } else { saved.len() };
        state.bubble.finish(crate::bubble::BubbleState::Processing, Some(opening_line(cfg!(target_os = "macos"), moving)), std::time::Duration::from_secs(8));
        match shared().open_now() {
            Ok(()) => state.bubble.hide(),
            Err(_) => state.bubble.error("FlowShip could not open your saved API keys. Add them again in Code if a task needs one."),
        }
        let ids: Vec<String> = saved.into_iter().map(|k| k.provider).collect();
        let missing = missing_providers(&ids);
        if !missing.is_empty() {
            log::warn!("{} saved key(s) are not in the vault", missing.len());
        }
    });
}

/// Saved keys that need attention (in the list, but not readable).
#[tauri::command]
pub async fn vault_key_problems(state: tauri::State<'_, crate::state::AppState>) -> Result<Vec<String>, String> {
    let ids: Vec<String> = state.db.keys_list()?.into_iter().map(|k| k.provider).collect();
    Ok(missing_providers(&ids))
}

/// The line shown while the vault opens at launch. Only macOS may ask for a
/// password; Windows Credential Manager never does.
///
/// `moving`: how many keys an older FlowShip saved one by one that move into the one item now. macOS
/// asks once for each of those, this one time, so the line says how many times to expect.
pub fn opening_line(macos: bool, moving: usize) -> String {
    match (macos, moving) {
        (false, _) => "Opening your saved API keys.".into(),
        (true, 0 | 1) => "Opening your saved API keys. macOS may ask for your password once.".into(),
        (true, n) => format!("Moving your {n} saved API keys into one Keychain item. macOS asks for your password {n} times, this one time only."),
    }
}

/// Old keys from earlier builds that the keychain refused (a Deny): they stay
/// where they are and are not asked for at launch. Settings shows one line
/// with "Try again". Never reads the keychain.
#[tauri::command]
pub async fn vault_held_keys() -> Result<Vec<String>, String> {
    Ok(shared().held().unwrap_or_default())
}

/// "Try again" in Settings: asks the keychain once more for those old keys
/// and moves in the ones it gives. Returns the ones still held.
#[tauri::command]
pub async fn vault_retry_held_keys() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| shared().retry_held()).await.map_err(|_| "The keychain did not answer.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A keychain in memory that counts what it is asked and can refuse old items.
    #[derive(Clone, Default)]
    struct Fake {
        item: Arc<Mutex<Option<String>>>,
        legacy: Arc<Mutex<BTreeMap<String, String>>>,
        refuse_legacy: Arc<Mutex<BTreeSet<String>>>,
        reads: Arc<AtomicUsize>,
        writes: Arc<AtomicUsize>,
        legacy_reads: Arc<AtomicUsize>,
        refuse: bool,
    }

    impl Store for Fake {
        fn read_all(&self) -> Result<Option<Content>, String> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if self.refuse {
                return Err("User canceled the operation.".into());
            }
            match self.item.lock().unwrap().clone() {
                Some(raw) => parse(&raw).map(Some),
                None => Ok(None),
            }
        }
        fn write(&self, _name: &str, content: &Content) -> Result<(), String> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            *self.item.lock().unwrap() = Some(render(content));
            Ok(())
        }
        fn legacy_read(&self, id: &str) -> Result<Option<String>, String> {
            self.legacy_reads.fetch_add(1, Ordering::SeqCst);
            if self.refuse_legacy.lock().unwrap().contains(id) {
                return Err("User canceled the operation.".into());
            }
            Ok(self.legacy.lock().unwrap().get(id).cloned())
        }
        fn legacy_remove(&self, id: &str) -> Result<(), String> {
            self.legacy.lock().unwrap().remove(id);
            Ok(())
        }
    }

    const LEGACY: &[&str] = &["anthropic", "openai", "groq"];

    #[test]
    fn vault_hands_out_the_model_record_key_only_when_it_is_open_and_never_reads_for_it() {
        let fake = Fake::default();
        *fake.item.lock().unwrap() = Some(render(&Content::default()));
        let vault = Vault::new(fake.clone(), LEGACY);
        // Not open this launch (nobody read it for saved keys): no key, and no keychain read for it, so no prompt.
        let made = || "made".to_string();
        for _ in 0..5 {
            assert_eq!(vault.open_secret(MODEL_RECORD_KEY, Some(&made)), None);
        }
        assert_eq!(fake.reads.load(Ordering::SeqCst), 0, "asking for the key never reads the keychain");
        // Opened for its own reasons (the one read of the launch). Only reading makes nothing and writes nothing.
        vault.open_now().unwrap();
        assert_eq!(vault.open_secret(MODEL_RECORD_KEY, None), None);
        assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
        // Where the record is signed, the key is made once and saved in the one item.
        assert_eq!(vault.open_secret(MODEL_RECORD_KEY, Some(&made)).as_deref(), Some("made"));
        let again = || "made again".to_string();
        assert_eq!(vault.open_secret(MODEL_RECORD_KEY, Some(&again)).as_deref(), Some("made"), "kept, not made again");
        assert_eq!(vault.open_secret(MODEL_RECORD_KEY, None).as_deref(), Some("made"));
        assert_eq!(fake.reads.load(Ordering::SeqCst), 1, "still the one read of the launch");
        assert_eq!(fake.writes.load(Ordering::SeqCst), 1, "one write, when it was made");
        assert_eq!(stored(&fake).secrets[MODEL_RECORD_KEY], "made", "in the one item");
        // The next launch reads it with the rest.
        let next = Vault::new(fake.clone(), LEGACY);
        next.open_now().unwrap();
        assert_eq!(next.open_secret(MODEL_RECORD_KEY, None).as_deref(), Some("made"));
    }

    fn stored(fake: &Fake) -> Content {
        parse(&fake.item.lock().unwrap().clone().unwrap()).unwrap()
    }

    #[test]
    fn vault_keeps_every_secret_in_one_item() {
        let fake = Fake::default();
        let vault = Vault::new(fake.clone(), LEGACY);
        vault.set(&provider("openai"), "sk-one").unwrap();
        vault.set(&provider("anthropic"), "sk-ant-two").unwrap();
        vault.set("account:session", "token-three").unwrap();
        let content = stored(&fake);
        assert_eq!(content.secrets.len(), 3, "one item holds all three");
        assert_eq!(content.secrets["provider:openai"], "sk-one");
        let next = Vault::new(fake.clone(), LEGACY);
        assert_eq!(next.get("account:session").unwrap().as_deref(), Some("token-three"));
    }

    #[test]
    fn vault_reads_the_keychain_once_per_launch() {
        let fake = Fake::default();
        *fake.item.lock().unwrap() = Some(render(&Content { version: 1, secrets: BTreeMap::from([(provider("openai"), "sk-one".to_string())]), pending: BTreeSet::new(), held: BTreeSet::new() }));
        let vault = Vault::new(fake.clone(), LEGACY);
        for _ in 0..50 {
            assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-one"));
            assert_eq!(vault.get(&provider("groq")).unwrap(), None);
        }
        assert_eq!(fake.reads.load(Ordering::SeqCst), 1, "fifty plans and tasks, one keychain read");
    }

    #[test]
    fn vault_save_and_remove_do_not_read_again() {
        let fake = Fake::default();
        *fake.item.lock().unwrap() = Some(render(&Content::default()));
        let vault = Vault::new(fake.clone(), LEGACY);
        vault.get(&provider("openai")).unwrap();
        vault.set(&provider("openai"), "sk-new").unwrap();
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-new"));
        vault.remove(&provider("openai")).unwrap();
        vault.remove(&provider("openai")).unwrap();
        assert_eq!(vault.get(&provider("openai")).unwrap(), None);
        assert_eq!(fake.reads.load(Ordering::SeqCst), 1);
        assert_eq!(fake.writes.load(Ordering::SeqCst), 2, "a missing secret's removal writes nothing");
    }

    #[test]
    fn vault_does_not_ask_again_after_a_refusal() {
        let fake = Fake { refuse: true, ..Fake::default() };
        let vault = Vault::new(fake.clone(), LEGACY);
        assert!(vault.get(&provider("openai")).is_err());
        assert!(vault.get(&provider("openai")).is_err());
        assert!(vault.set(&provider("openai"), "sk").is_err(), "a save must not replace the item while the others are unread");
        assert_eq!(fake.reads.load(Ordering::SeqCst), 1);
        assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn vault_unreadable_content_changes_nothing() {
        let fake = Fake::default();
        *fake.item.lock().unwrap() = Some("{not json".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert!(vault.get(&provider("openai")).is_err());
        assert!(vault.set(&provider("openai"), "sk").is_err());
        assert_eq!(fake.item.lock().unwrap().as_deref(), Some("{not json"), "the item is left as it was");
        assert!(!vault.get(&provider("openai")).unwrap_err().contains("sk"));
    }

    #[test]
    fn vault_concurrent_saves_keep_both() {
        let fake = Fake::default();
        let vault = Arc::new(Vault::new(fake.clone(), LEGACY));
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let v = vault.clone();
                std::thread::spawn(move || v.set(&format!("provider:p{i}"), "k").unwrap())
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(stored(&fake).secrets.len(), 8);
    }

    #[test]
    fn vault_missing_tells_which_saved_keys_are_not_there() {
        let fake = Fake::default();
        let vault = Vault::new(fake.clone(), LEGACY);
        let names = vec![provider("openai"), provider("groq")];
        assert_eq!(vault.missing(&names), None, "never reads the keychain to answer");
        vault.set(&provider("openai"), "sk").unwrap();
        assert_eq!(vault.missing(&names), Some(vec![provider("groq")]));
    }

    #[test]
    fn vault_migration_moves_old_items_once_and_removes_them() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        fake.legacy.lock().unwrap().insert("groq".into(), "gsk-old".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"));
        assert_eq!(vault.get(&provider("groq")).unwrap().as_deref(), Some("gsk-old"));
        assert_eq!(vault.get(&provider("anthropic")).unwrap(), None);
        assert!(fake.legacy.lock().unwrap().is_empty(), "the old items are gone");
        assert!(stored(&fake).pending.is_empty());
        let reads = fake.legacy_reads.load(Ordering::SeqCst);
        assert_eq!(reads, LEGACY.len());
        let next = Vault::new(fake.clone(), LEGACY);
        assert_eq!(next.names().unwrap(), vec!["provider:groq".to_string(), "provider:openai".to_string()]);
        assert_eq!(fake.legacy_reads.load(Ordering::SeqCst), reads, "nothing left to move: old items are not looked at again");
    }

    #[test]
    fn vault_migration_with_nothing_to_move_writes_nothing() {
        let fake = Fake::default();
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap(), None);
        assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
        assert!(fake.item.lock().unwrap().is_none());
    }

    #[test]
    fn vault_migration_keeps_a_denied_item_and_moves_it_on_try_again() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("anthropic".into(), "sk-ant-old".into());
        fake.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        fake.refuse_legacy.lock().unwrap().insert("anthropic".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"));
        assert_eq!(vault.get(&provider("anthropic")).unwrap(), None);
        assert!(fake.legacy.lock().unwrap().contains_key("anthropic"), "a denied item is never deleted");
        assert!(stored(&fake).pending.contains("anthropic"));
        // The user saves another key the same launch: the pending item is still remembered.
        vault.set(&provider("groq"), "gsk").unwrap();
        assert!(stored(&fake).pending.contains("anthropic"));
        // Next launch it is not asked for; the user chooses Try again and allows it: it moves, and the old item goes.
        fake.refuse_legacy.lock().unwrap().clear();
        let next = Vault::new(fake.clone(), LEGACY);
        assert_eq!(next.get(&provider("anthropic")).unwrap(), None, "not asked for at launch");
        assert_eq!(next.retry_held().unwrap(), Vec::<String>::new());
        assert_eq!(next.get(&provider("anthropic")).unwrap().as_deref(), Some("sk-ant-old"));
        assert!(fake.legacy.lock().unwrap().is_empty());
        assert!(stored(&fake).pending.is_empty());
    }

    #[test]
    fn vault_migration_when_every_old_item_is_denied_then_a_key_is_saved() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        fake.refuse_legacy.lock().unwrap().insert("openai".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap(), None);
        vault.set(&provider("groq"), "gsk").unwrap();
        fake.refuse_legacy.lock().unwrap().clear();
        let next = Vault::new(fake.clone(), LEGACY);
        assert_eq!(next.held(), None, "nothing read yet");
        next.open_now().unwrap();
        assert_eq!(next.held(), Some(vec!["openai".to_string()]), "still waiting, and not asked for at launch");
        assert_eq!(next.retry_held().unwrap(), Vec::<String>::new());
        assert_eq!(next.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"), "moved on Try again");
        assert_eq!(next.get(&provider("groq")).unwrap().as_deref(), Some("gsk"));
    }

    #[test]
    fn vault_refuses_json_of_another_shape_and_never_overwrites_it() {
        // Valid JSON that is not a vault: an empty object, missing fields, a newer version, another type.
        let other = [
            r#"{}"#.to_string(),
            r#"{"version":1}"#.to_string(),
            r#"{"version":1,"pending":[]}"#.to_string(),
            r#"{"version":1,"secrets":["sk-keep"]}"#.to_string(),
            r#"{"version":1,"secrets":{"provider:openai":"sk-keep"},"pending":"groq"}"#.to_string(),
            r#"{"version":0,"secrets":{"provider:openai":"sk-keep"}}"#.to_string(),
            r#"{"version":2,"secrets":{"provider:openai":"sk-keep"}}"#.to_string(),
            r#"{"secrets":{"provider:openai":"sk-keep"}}"#.to_string(),
            r#"{"secrets":{"provider:openai":"sk-keep"},"pending":[]}"#.to_string(),
            r#"{"version":99,"secrets":{"provider:openai":"sk-keep"},"pending":[],"held":[],"more":{}}"#.to_string(),
            r#"[]"#.to_string(),
            r#""text""#.to_string(),
        ];
        for raw in other {
            assert!(parse(&raw).is_err(), "{raw} is not a vault this build can read");
            let fake = Fake::default();
            *fake.item.lock().unwrap() = Some(raw.clone());
            let vault = Vault::new(fake.clone(), LEGACY);
            assert!(vault.get(&provider("openai")).is_err(), "{raw}");
            assert!(vault.set(&provider("groq"), "gsk").is_err(), "{raw}: a save must not replace what was not read");
            assert!(vault.remove(&provider("openai")).is_err(), "{raw}");
            assert_eq!(fake.item.lock().unwrap().as_deref(), Some(raw.as_str()), "the item is left as it was");
            assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
        }
        // What earlier builds of the vault wrote still reads.
        let v1 = parse(r#"{"version":1,"secrets":{"provider:openai":"sk-one"},"pending":["groq"]}"#).unwrap();
        assert_eq!(v1.secrets["provider:openai"], "sk-one");
        assert!(v1.pending.contains("groq") && v1.held.is_empty());
    }

    /// The first build of the vault wrote `{"version":1,"secrets":{...}}`,
    /// with no `pending`. That item still opens: its keys are usable, a save
    /// keeps them, and the item is rewritten in today's shape.
    #[test]
    fn vault_reads_the_first_builds_item_without_pending() {
        let first = r#"{"version":1,"secrets":{"provider:openai":"sk-first","account:session":"tok"}}"#;
        let read = parse(first).expect("the first build's item is a vault");
        assert_eq!(read.secrets["provider:openai"], "sk-first");
        assert!(read.pending.is_empty() && read.held.is_empty(), "nothing waits to move in");
        let fake = Fake::default();
        *fake.item.lock().unwrap() = Some(first.to_string());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-first"), "the key is usable");
        assert_eq!(vault.get("account:session").unwrap().as_deref(), Some("tok"));
        assert_eq!(fake.legacy_reads.load(Ordering::SeqCst), 0, "no old item is asked for: they moved in when that item was made");
        vault.set(&provider("groq"), "gsk-new").expect("saving works");
        let content = stored(&fake);
        assert_eq!(content.secrets[&provider("openai")], "sk-first", "the old key is kept");
        assert_eq!(content.secrets[&provider("groq")], "gsk-new");
        assert_eq!(content.version, VERSION);
        let raw = fake.item.lock().unwrap().clone().unwrap();
        assert!(raw.contains("\"pending\":[]"), "rewritten in today's shape: {raw}");
        // Only that one shape: a version 1 item without secrets is still refused (see the test above).
        assert!(parse(r#"{"version":1,"pending":[]}"#).is_err());
    }

    #[test]
    fn vault_migration_asks_for_a_denied_old_key_once_not_at_every_launch() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("anthropic".into(), "sk-ant-old".into());
        fake.refuse_legacy.lock().unwrap().insert("anthropic".into());
        let first = Vault::new(fake.clone(), LEGACY);
        assert_eq!(first.get(&provider("anthropic")).unwrap(), None);
        let asked = fake.legacy_reads.load(Ordering::SeqCst);
        // The user keeps saying Deny: the next launches do not ask again.
        for _ in 0..3 {
            let next = Vault::new(fake.clone(), LEGACY);
            next.open_now().unwrap();
            assert_eq!(next.held(), Some(vec!["anthropic".to_string()]), "Settings shows the old key with a way to try again");
        }
        assert_eq!(fake.legacy_reads.load(Ordering::SeqCst), asked, "one Deny, no more questions at launch");
        assert!(fake.legacy.lock().unwrap().contains_key("anthropic"), "the old key stays where it is");
    }

    #[test]
    fn vault_try_again_moves_a_held_old_key_when_allowed() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("anthropic".into(), "sk-ant-old".into());
        fake.refuse_legacy.lock().unwrap().insert("anthropic".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        vault.open_now().unwrap();
        // Try again, still Deny: it stays held, nothing is lost.
        assert_eq!(vault.retry_held().unwrap(), vec!["anthropic".to_string()]);
        assert!(fake.legacy.lock().unwrap().contains_key("anthropic"));
        // Try again, Allow: the key moves in and the old item goes.
        fake.refuse_legacy.lock().unwrap().clear();
        assert_eq!(vault.retry_held().unwrap(), Vec::<String>::new());
        assert_eq!(vault.get(&provider("anthropic")).unwrap().as_deref(), Some("sk-ant-old"));
        assert!(fake.legacy.lock().unwrap().is_empty());
        let content = stored(&fake);
        assert!(content.pending.is_empty() && content.held.is_empty());
    }

    #[test]
    fn vault_removing_a_key_in_flowship_forgets_its_old_item() {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("anthropic".into(), "sk-ant-old".into());
        fake.refuse_legacy.lock().unwrap().insert("anthropic".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        assert_eq!(vault.get(&provider("anthropic")).unwrap(), None);
        assert!(stored(&fake).pending.contains("anthropic"));
        // The user removes the Anthropic key in FlowShip: it is no longer pending, held, or asked for.
        vault.remove(&provider("anthropic")).unwrap();
        let content = stored(&fake);
        assert!(!content.pending.contains("anthropic") && !content.held.contains("anthropic"), "{content:?}");
        fake.refuse_legacy.lock().unwrap().clear();
        let reads = fake.legacy_reads.load(Ordering::SeqCst);
        let next = Vault::new(fake.clone(), LEGACY);
        assert_eq!(next.get(&provider("anthropic")).unwrap(), None, "a removed key does not come back");
        assert_eq!(fake.legacy_reads.load(Ordering::SeqCst), reads);
        // Saving a new key for a provider also ends the wait for its old item.
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        fake.refuse_legacy.lock().unwrap().insert("openai".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        vault.set(&provider("openai"), "sk-new").unwrap();
        let content = stored(&fake);
        assert!(!content.pending.contains("openai") && !content.held.contains("openai"));
    }

    #[test]
    fn vault_opening_line_names_the_password_only_on_macos() {
        assert_eq!(opening_line(true, 0), "Opening your saved API keys. macOS may ask for your password once.");
        assert_eq!(opening_line(true, 1), "Opening your saved API keys. macOS may ask for your password once.");
        assert_eq!(opening_line(false, 0), "Opening your saved API keys.");
        assert!(!opening_line(false, 3).contains("macOS") && !opening_line(false, 3).contains("password"));
        // Several keys from an older FlowShip: the line says how many times macOS asks, and that it is once only.
        assert_eq!(opening_line(true, 3), "Moving your 3 saved API keys into one Keychain item. macOS asks for your password 3 times, this one time only.");
    }

    #[test]
    fn vault_a_new_vault_asks_only_for_the_old_items_of_keys_the_database_lists() {
        // Two old items are in the keychain, but the database lists one key: only that one is read (one question).
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("anthropic".into(), "sk-ant-old".into());
        fake.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        let vault = Vault::new(fake.clone(), LEGACY);
        vault.only_saved(&["openai".to_string()]);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"));
        assert_eq!(fake.legacy_reads.load(Ordering::SeqCst), 1, "one old item read, so one question");
        assert_eq!(vault.get(&provider("anthropic")).unwrap(), None);
        assert!(fake.legacy.lock().unwrap().contains_key("anthropic"), "the old item nobody uses is left alone");
        // A fresh install (the database lists nothing) never asks for an old item at all.
        let fresh = Fake::default();
        fresh.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        let vault = Vault::new(fresh.clone(), LEGACY);
        vault.only_saved(&[]);
        assert_eq!(vault.get(&provider("openai")).unwrap(), None);
        assert_eq!(fresh.legacy_reads.load(Ordering::SeqCst), 0, "no old item is read, so macOS never asks");
        // Not told (the database could not be read): every old item is asked for, as before.
        let untold = Fake::default();
        untold.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        let vault = Vault::new(untold.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"));
    }

    #[test]
    fn vault_an_item_that_existed_is_handed_to_the_store_once_per_launch_to_take_over() {
        #[derive(Clone, Default)]
        struct Adopting {
            inner: Fake,
            adopted: Arc<AtomicUsize>,
        }
        impl Store for Adopting {
            fn read_all(&self) -> Result<Option<Content>, String> {
                self.inner.read_all()
            }
            fn write(&self, name: &str, content: &Content) -> Result<(), String> {
                self.inner.write(name, content)
            }
            fn legacy_read(&self, id: &str) -> Result<Option<String>, String> {
                self.inner.legacy_read(id)
            }
            fn legacy_remove(&self, id: &str) -> Result<(), String> {
                self.inner.legacy_remove(id)
            }
            fn adopt(&self, _content: &Content) {
                self.adopted.fetch_add(1, Ordering::SeqCst);
            }
        }
        // No item yet: nothing to take over.
        let store = Adopting::default();
        let vault = Vault::new(store.clone(), LEGACY);
        vault.only_saved(&[]);
        vault.set(&provider("openai"), "sk-one").unwrap();
        assert_eq!(store.adopted.load(Ordering::SeqCst), 0);
        // The next launch reads the item once and offers it to the store once, however often keys are used.
        let next = Vault::new(store.clone(), LEGACY);
        for _ in 0..4 {
            assert_eq!(next.get(&provider("openai")).unwrap().as_deref(), Some("sk-one"));
        }
        assert_eq!(store.adopted.load(Ordering::SeqCst), 1);
        // A read the keychain refused is never offered.
        let refused = Adopting { inner: Fake { refuse: true, ..Fake::default() }, ..Adopting::default() };
        assert!(Vault::new(refused.clone(), LEGACY).get("x").is_err());
        assert_eq!(refused.adopted.load(Ordering::SeqCst), 0);
    }

    /// Keychain items in memory. `foreign` are the accounts another build made: reading one is a question
    /// (counted). `fail_write` makes the next write of that account fail, like a keychain error or a crash.
    #[derive(Default)]
    struct FakeItems {
        items: Mutex<BTreeMap<String, Vec<u8>>>,
        foreign: Mutex<BTreeSet<String>>,
        questions: AtomicUsize,
        fail_write: Mutex<Option<String>>,
    }

    impl Items for FakeItems {
        fn read(&self, account: &str) -> Result<Option<Vec<u8>>, String> {
            let found = self.items.lock().unwrap().get(account).cloned();
            if found.is_some() && self.foreign.lock().unwrap().contains(account) {
                self.questions.fetch_add(1, Ordering::SeqCst);
            }
            Ok(found)
        }
        fn write(&self, account: &str, bytes: &[u8]) -> Result<(), String> {
            if self.fail_write.lock().unwrap().as_deref() == Some(account) {
                *self.fail_write.lock().unwrap() = None;
                return Err("the keychain did not save".into());
            }
            // Replacing what an item holds keeps who made it; a new item is this build's own.
            self.items.lock().unwrap().insert(account.to_string(), bytes.to_vec());
            Ok(())
        }
        fn delete(&self, account: &str) -> Result<(), String> {
            self.items.lock().unwrap().remove(account);
            self.foreign.lock().unwrap().remove(account);
            Ok(())
        }
    }

    #[test]
    fn vault_take_over_makes_the_item_this_builds_own_so_macos_asks_once_and_not_at_every_launch() {
        let items = FakeItems::default();
        items.items.lock().unwrap().insert(ACCOUNT.into(), b"keys".to_vec());
        items.foreign.lock().unwrap().insert(ACCOUNT.into());
        // The one read of the launch: another build made the item, so macOS asks once.
        let bytes = read_item(&items).unwrap().unwrap();
        assert_eq!(items.questions.load(Ordering::SeqCst), 1);
        take_over(&items, &bytes).unwrap();
        assert_eq!(items.questions.load(Ordering::SeqCst), 1, "taking over reads only what this build made: no question");
        assert!(!items.foreign.lock().unwrap().contains(ACCOUNT), "the item is this build's own");
        assert_eq!(items.items.lock().unwrap().get(ACCOUNT).map(Vec::as_slice), Some(&b"keys"[..]));
        assert!(!items.items.lock().unwrap().contains_key(MOVING), "the copy is gone");
        // Later launches of this build: no question, however the person answered the first one.
        for _ in 0..5 {
            assert_eq!(read_item(&items).unwrap().as_deref(), Some(&b"keys"[..]));
        }
        assert_eq!(items.questions.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn vault_take_over_never_loses_the_keys_when_it_stops_half_way() {
        // The copy cannot be written: the item is untouched.
        let items = FakeItems::default();
        items.items.lock().unwrap().insert(ACCOUNT.into(), b"keys".to_vec());
        *items.fail_write.lock().unwrap() = Some(MOVING.into());
        assert!(take_over(&items, b"keys").is_err());
        assert_eq!(read_item(&items).unwrap().as_deref(), Some(&b"keys"[..]));
        // The old item is gone and the new one cannot be written (or the app stops there): the copy holds the keys,
        // the next read finds it, and the next take-over finishes the job.
        *items.fail_write.lock().unwrap() = Some(ACCOUNT.into());
        assert!(take_over(&items, b"keys").is_err());
        assert!(!items.items.lock().unwrap().contains_key(ACCOUNT));
        assert_eq!(read_item(&items).unwrap().as_deref(), Some(&b"keys"[..]), "read from the copy");
        take_over(&items, b"keys").unwrap();
        assert_eq!(items.items.lock().unwrap().get(ACCOUNT).map(Vec::as_slice), Some(&b"keys"[..]));
        assert!(!items.items.lock().unwrap().contains_key(MOVING));
    }

    /* The Windows store: the same vault through the protected file (W24). DPAPI only exists on Windows, so a
    reversible stand-in protects the bytes here; the file format, the reads, the writes and the move from the
    old per-provider items are the code the Windows build runs. */

    /// A stand-in for DPAPI that never leaves the plain bytes on disk.
    struct Scramble;

    impl sealed::Protect for Scramble {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().rev().map(|b| b ^ 0x5A).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            Ok(sealed.iter().rev().map(|b| b ^ 0x5A).collect())
        }
    }

    /// The Windows store over a scratch folder, with Credential Manager's old items in memory.
    #[derive(Clone)]
    struct WindowsFake {
        dir: std::path::PathBuf,
        legacy: Arc<Mutex<BTreeMap<String, String>>>,
    }

    impl WindowsFake {
        fn new(tag: &str) -> WindowsFake {
            let dir = std::env::temp_dir().join(format!("fs-vault-win-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            WindowsFake { dir, legacy: Arc::default() }
        }
        fn file(&self) -> sealed::SealedFile<Scramble> {
            sealed::SealedFile::new(&self.dir, Scramble)
        }
        fn on_disk(&self) -> Vec<u8> {
            std::fs::read(self.dir.join(sealed::FILE_NAME)).unwrap()
        }
    }

    impl Store for WindowsFake {
        fn read_all(&self) -> Result<Option<Content>, String> {
            read_sealed(&self.file())
        }
        fn write(&self, _name: &str, content: &Content) -> Result<(), String> {
            write_sealed(&self.file(), content)
        }
        fn legacy_read(&self, id: &str) -> Result<Option<String>, String> {
            Ok(self.legacy.lock().unwrap().get(id).cloned())
        }
        fn legacy_remove(&self, id: &str) -> Result<(), String> {
            self.legacy.lock().unwrap().remove(id);
            Ok(())
        }
    }

    #[test]
    fn vault_windows_file_holds_everything_in_one_protected_item_without_a_size_cap() {
        let store = WindowsFake::new("one");
        let vault = Vault::new(store.clone(), LEGACY);
        let long_token = "t".repeat(5000);
        vault.set(&provider("openai"), "sk-one").unwrap();
        vault.set("account:session", &long_token).unwrap();
        let bytes = store.on_disk();
        assert!(bytes.starts_with(b"FSVAULT\x01"), "the container's header");
        assert!(bytes.len() > 2560, "more than one Credential Manager entry could hold");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("sk-one") && !text.contains("account:session") && !text.contains("tttt"), "nothing readable on disk");
        // The same JSON shape as the Mac's keychain item.
        let plain = String::from_utf8(store.file().read().unwrap().unwrap()).unwrap();
        let content = parse(&plain).unwrap();
        assert_eq!(content, Content { version: VERSION, secrets: BTreeMap::from([(provider("openai"), "sk-one".into()), ("account:session".into(), long_token.clone())]), ..Content::default() });
        assert!(plain.contains("\"pending\":[]") && plain.contains("\"held\":[]"));
        // The next launch reads it back.
        let next = Vault::new(store.clone(), LEGACY);
        assert_eq!(next.get("account:session").unwrap().as_deref(), Some(long_token.as_str()));
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn vault_windows_moves_the_old_per_provider_credentials_in_once() {
        let store = WindowsFake::new("move");
        store.legacy.lock().unwrap().insert("openai".into(), "sk-old".into());
        store.legacy.lock().unwrap().insert("groq".into(), "gsk-old".into());
        let vault = Vault::new(store.clone(), LEGACY);
        assert_eq!(vault.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"));
        assert_eq!(vault.get(&provider("groq")).unwrap().as_deref(), Some("gsk-old"));
        assert!(store.legacy.lock().unwrap().is_empty(), "the old credentials go once the file holds their keys");
        let content = read_sealed(&store.file()).unwrap().unwrap();
        assert!(content.pending.is_empty() && content.held.is_empty());
        // Nothing to move the next time: old items are not looked at again.
        store.legacy.lock().unwrap().insert("openai".into(), "sk-stale".into());
        let next = Vault::new(store.clone(), LEGACY);
        assert_eq!(next.get(&provider("openai")).unwrap().as_deref(), Some("sk-old"), "the vault's key wins; a stray old item is not read");
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn vault_windows_file_that_cannot_be_read_changes_nothing() {
        use sealed::Protect as _;
        let store = WindowsFake::new("bad");
        std::fs::create_dir_all(&store.dir).unwrap();
        // Not a vault file, a vault file of a newer format, and a file of another shape inside.
        let other_shape = sealed::seal(&Scramble.protect(br#"{"version":1}"#).unwrap()).unwrap();
        let newer = sealed::seal(&Scramble.protect(br#"{"version":2,"secrets":{},"pending":[],"held":[]}"#).unwrap()).unwrap();
        for bytes in [b"{not a vault".to_vec(), other_shape, newer] {
            std::fs::write(store.dir.join(sealed::FILE_NAME), &bytes).unwrap();
            let vault = Vault::new(store.clone(), LEGACY);
            let err = vault.get(&provider("openai")).unwrap_err();
            assert!(!err.contains("keychain"), "Windows words: {err}");
            assert!(vault.set(&provider("openai"), "sk").is_err(), "a save must not replace what was not read");
            assert_eq!(store.on_disk(), bytes, "the file is left as it was");
        }
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn vault_in_tests_is_memory_only() {
        // The shared vault of a test build is the in-memory store: no test reaches a real keychain.
        set("provider:test-only", "x").unwrap();
        assert_eq!(get("provider:test-only").unwrap().as_deref(), Some("x"));
        remove("provider:test-only").unwrap();
    }
}
