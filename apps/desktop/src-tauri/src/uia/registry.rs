//! Element ids. Each outline registers the elements it returns; an id names
//! one of them for as long as the window it came from is still the window the
//! outline read. Reading the same window again keeps the ids (an element seen
//! before gets the id it had); reading another window, or noticing that the
//! window changed, starts a new generation, and every older id is stale.
//!
//! Ids look like `e3-17` (generation 3, element 17). They are opaque to
//! callers: only this module reads them.

use super::{Info, UiaError};
use std::collections::HashMap;

/// At most this many elements are remembered per generation.
const MAX_ENTRIES: usize = 20_000;

/// The window an outline read: the app's process and its window element.
#[derive(Clone)]
pub struct Scope<H> {
    pub pid: i32,
    pub window: H,
    /// The outline was of the front app (no app was named), so the ids also
    /// expire when another app comes to the front.
    pub front: bool,
}

pub struct Entry<H> {
    pub handle: H,
    pub info: Info,
}

pub struct Registry<H> {
    generation: u64,
    scope: Option<Scope<H>>,
    entries: Vec<Entry<H>>,
    /// Platform hash of each handle to its indexes, to find an element seen before.
    by_hash: HashMap<u64, Vec<usize>>,
}

impl<H: Clone> Default for Registry<H> {
    fn default() -> Self {
        Registry { generation: 1, scope: None, entries: Vec::new(), by_hash: HashMap::new() }
    }
}

impl<H: Clone> Registry<H> {
    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn scope(&self) -> Option<&Scope<H>> {
        self.scope.as_ref()
    }

    /// Every id handed out so far stops working.
    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.scope = None;
        self.entries.clear();
        self.by_hash.clear();
    }

    /// Starts reading `scope`. The same window (and the same front-app rule)
    /// keeps the ids; anything else starts a new generation. Returns true when
    /// the ids changed.
    pub fn enter(&mut self, scope: Scope<H>, same: impl Fn(&H, &H) -> bool) -> bool {
        let kept = self.scope.as_ref().is_some_and(|s| s.pid == scope.pid && s.front == scope.front && same(&s.window, &scope.window));
        if kept {
            return false;
        }
        self.invalidate();
        self.scope = Some(scope);
        true
    }

    /// The id for an element of the current scope: the one it already has, or
    /// a new one. Its information is refreshed either way.
    pub fn add(&mut self, handle: H, info: Info, hash: u64, same: impl Fn(&H, &H) -> bool) -> Option<String> {
        if let Some(indexes) = self.by_hash.get(&hash)
            && let Some(&index) = indexes.iter().find(|&&i| same(&self.entries[i].handle, &handle))
        {
            self.entries[index].info = info;
            return Some(self.id(index));
        }
        if self.entries.len() >= MAX_ENTRIES {
            return None;
        }
        let index = self.entries.len();
        self.entries.push(Entry { handle, info });
        self.by_hash.entry(hash).or_default().push(index);
        Some(self.id(index))
    }

    fn id(&self, index: usize) -> String {
        format!("e{}-{}", self.generation, index + 1)
    }

    /// The element an id names, if the id is from this generation.
    pub fn get(&self, id: &str) -> Result<&Entry<H>, UiaError> {
        let (generation, index) = parse(id).ok_or_else(|| UiaError::UnknownId(id.to_string()))?;
        if generation != self.generation {
            return Err(UiaError::Stale);
        }
        index.checked_sub(1).and_then(|i| self.entries.get(i)).ok_or_else(|| UiaError::UnknownId(id.to_string()))
    }
}

/// `e3-17` as (3, 17).
fn parse(id: &str) -> Option<(u64, usize)> {
    let (generation, index) = id.trim().strip_prefix('e')?.split_once('-')?;
    Some((generation.parse().ok()?, index.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &u32, b: &u32) -> bool {
        a == b
    }

    fn info(label: &str) -> Info {
        Info { role: "AXButton".into(), title: label.into(), ..Info::default() }
    }

    fn scope(pid: i32, window: u32) -> Scope<u32> {
        Scope { pid, window, front: true }
    }

    #[test]
    fn ids_name_elements_until_the_window_changes() {
        let mut r: Registry<u32> = Registry::default();
        assert!(r.enter(scope(10, 1), same));
        let ok = r.add(100, info("OK"), 100, same).unwrap();
        let cancel = r.add(101, info("Cancel"), 101, same).unwrap();
        assert_ne!(ok, cancel);
        assert_eq!(r.get(&ok).unwrap().info.title, "OK");

        // Reading the same window again keeps the ids, and a known element keeps its id.
        assert!(!r.enter(scope(10, 1), same));
        assert_eq!(r.add(101, info("Cancel now"), 101, same).unwrap(), cancel);
        assert_eq!(r.get(&cancel).unwrap().info.title, "Cancel now");

        // Another window: every old id is stale, new ones work.
        assert!(r.enter(scope(10, 2), same));
        assert_eq!(r.get(&ok).err(), Some(UiaError::Stale));
        let save = r.add(100, info("Save"), 100, same).unwrap();
        assert_ne!(save, ok, "a new generation never reuses an old id");
        assert_eq!(r.get(&save).unwrap().info.title, "Save");

        // Another app, or the same window read as a named app instead of the front app.
        assert!(r.enter(scope(11, 2), same));
        assert!(r.enter(Scope { pid: 11, window: 2, front: false }, same));
        assert_eq!(r.get(&save).err(), Some(UiaError::Stale));
    }

    #[test]
    fn hash_collisions_still_tell_elements_apart() {
        let mut r: Registry<u32> = Registry::default();
        r.enter(scope(1, 1), same);
        let a = r.add(1, info("A"), 7, same).unwrap();
        let b = r.add(2, info("B"), 7, same).unwrap();
        assert_ne!(a, b);
        assert_eq!(r.get(&b).unwrap().info.title, "B");
    }

    #[test]
    fn bad_and_unknown_ids_are_errors() {
        let mut r: Registry<u32> = Registry::default();
        r.enter(scope(1, 1), same);
        let a = r.add(1, info("A"), 1, same).unwrap();
        let generation = r.generation();
        assert_eq!(a, format!("e{generation}-1"));
        for bad in ["", "e", "x1-1", "e1", "e1-x", "eone-1"] {
            assert_eq!(r.get(bad).err(), Some(UiaError::UnknownId(bad.to_string())), "{bad}");
        }
        let missing = format!("e{generation}-99");
        assert_eq!(r.get(&missing).err(), Some(UiaError::UnknownId(missing.clone())));
        assert_eq!(r.get(&format!("e{generation}-0")).err(), Some(UiaError::UnknownId(format!("e{generation}-0"))));
        r.invalidate();
        assert_eq!(r.get(&a).err(), Some(UiaError::Stale));
        assert!(r.scope().is_none());
    }
}
