//! Names from Contacts, for what Flow knows (D83). Only names are read:
//! first, last, nickname, and company. Never numbers, emails, addresses, or
//! notes. macOS asks the user first, with the reason in FlowShip's
//! Info.plist (NSContactsUsageDescription); the hardened runtime needs the
//! address book entitlement too (entitlements.plist).

use super::{Note, Source};
use crate::db::KnownInput;

#[cfg(target_os = "macos")]
pub fn names() -> Result<Vec<KnownInput>, Note> {
    imp::names()
}

/// Windows: the Windows Contacts folder (idea 9, `platform::windows::known`).
#[cfg(target_os = "windows")]
pub fn names() -> Result<Vec<KnownInput>, Note> {
    let contacts = crate::platform::windows::known::contact_names().map_err(|e| Note { source: Source::Contacts, text: format!("The Windows Contacts folder could not be read: {e}"), fix: None })?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (given, family, nickname, company) in contacts {
        from_contact(&given, &family, &nickname, &company, &mut out, &mut seen);
    }
    Ok(out)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn names() -> Result<Vec<KnownInput>, Note> {
    Err(Note { source: Source::Contacts, text: "Contacts are read on macOS only.".into(), fix: None })
}

/// Contacts permission for the setup's permission pass: the state, and with
/// `ask` macOS's question when it has not been answered yet.
#[cfg(target_os = "macos")]
pub fn permission(ask: bool) -> crate::platform::PermissionState {
    imp::permission(ask)
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn permission(_ask: bool) -> crate::platform::PermissionState {
    crate::platform::PermissionState::Granted
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn denied() -> Note {
    Note { source: Source::Contacts, text: "Contacts are off for FlowShip in System Settings, so no names were read from them.".into(), fix: Some("contacts".into()) }
}

/// People and companies from one contact's names, with no duplicates.
pub fn from_contact(given: &str, family: &str, nickname: &str, company: &str, out: &mut Vec<KnownInput>, seen: &mut std::collections::HashSet<(String, String)>) {
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (given, family, nickname, company) = (clean(given), clean(family), clean(nickname), clean(company));
    let usable = |s: &str| !s.is_empty() && s.chars().count() <= 60 && s.chars().any(char::is_alphabetic);
    let full = format!("{given} {family}").trim().to_string();
    let mut push = |kind: &str, name: &str, detail: Option<String>| {
        if usable(name) && seen.insert((kind.to_string(), name.to_lowercase())) {
            out.push(KnownInput { kind: kind.into(), name: name.to_string(), detail, ..KnownInput::default() });
        }
    };
    push("person", &full, None);
    if !nickname.is_empty() && !nickname.eq_ignore_ascii_case(&given) {
        push("person", &nickname, usable(&full).then(|| full.clone()));
    }
    push("word", &company, None);
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{denied, from_contact};
    use crate::db::KnownInput;
    use crate::knowledge::{Note, Source};
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained, autoreleasepool};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSArray, NSString};
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    #[link(name = "Contacts", kind = "framework")]
    unsafe extern "C" {}

    /// CNEntityTypeContacts.
    const CONTACTS: isize = 0;
    /// CNAuthorizationStatus values.
    const NOT_DETERMINED: isize = 0;
    const AUTHORIZED: isize = 3;
    const LIMITED: isize = 4;
    /// How long the user has to answer macOS's question.
    const ASK_TIMEOUT: Duration = Duration::from_secs(180);
    /// Contacts read at most.
    const MAX_CONTACTS: usize = 6000;

    /// Names so far, the (kind, name) pairs already kept, and contacts seen.
    type Found = (Vec<KnownInput>, HashSet<(String, String)>, usize);

    fn unreadable() -> Note {
        Note { source: Source::Contacts, text: "Contacts could not be read on this Mac.".into(), fix: None }
    }

    pub fn permission(want: bool) -> crate::platform::PermissionState {
        use crate::platform::PermissionState;
        let Some(store_class) = AnyClass::get(c"CNContactStore") else { return PermissionState::Restricted };
        // SAFETY: as in `names`; it never prompts.
        let status: isize = unsafe { msg_send![store_class, authorizationStatusForEntityType: CONTACTS] };
        match status {
            AUTHORIZED | LIMITED => PermissionState::Granted,
            NOT_DETERMINED if want => {
                // SAFETY: +new on CNContactStore returns a retained store.
                let store: Retained<AnyObject> = unsafe { msg_send![store_class, new] };
                if ask(&store) { PermissionState::Granted } else { PermissionState::Denied }
            }
            NOT_DETERMINED => PermissionState::NotDetermined,
            1 => PermissionState::Restricted,
            _ => PermissionState::Denied,
        }
    }

    pub fn names() -> Result<Vec<KnownInput>, Note> {
        let store_class = AnyClass::get(c"CNContactStore").ok_or_else(unreadable)?;
        // SAFETY: +[CNContactStore authorizationStatusForEntityType:] takes a
        // CNEntityType (NSInteger) and returns a CNAuthorizationStatus; it never prompts.
        let status: isize = unsafe { msg_send![store_class, authorizationStatusForEntityType: CONTACTS] };
        // SAFETY: +new on CNContactStore returns a retained store.
        let store: Retained<AnyObject> = unsafe { msg_send![store_class, new] };
        if status == NOT_DETERMINED {
            if !ask(&store) {
                return Err(denied());
            }
        } else if status != AUTHORIZED && status != LIMITED {
            return Err(denied());
        }
        read(&store)
    }

    /// Shows macOS's question and waits for the answer.
    fn ask(store: &AnyObject) -> bool {
        let (tx, rx) = mpsc::channel::<bool>();
        let tx = Mutex::new(Some(tx));
        let handler = RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(granted.as_bool());
            }
        });
        // SAFETY: -requestAccessForEntityType:completionHandler: takes a
        // CNEntityType and a block (BOOL, NSError *); Contacts copies the block
        // and calls it once, on a queue of its own.
        unsafe {
            let _: () = msg_send![store, requestAccessForEntityType: CONTACTS, completionHandler: &*handler];
        }
        rx.recv_timeout(ASK_TIMEOUT).unwrap_or(false)
    }

    fn text(contact: &AnyObject, read: fn(&AnyObject) -> Option<Retained<NSString>>) -> String {
        read(contact).map(|s| s.to_string()).unwrap_or_default()
    }

    fn read(store: &AnyObject) -> Result<Vec<KnownInput>, Note> {
        let request_class = AnyClass::get(c"CNContactFetchRequest").ok_or_else(unreadable)?;
        // The keys are the property names (CNContactGivenNameKey is "givenName").
        let keys: Vec<Retained<NSString>> = ["givenName", "familyName", "nickname", "organizationName"].iter().map(|k| NSString::from_str(k)).collect();
        let keys = NSArray::from_retained_slice(&keys);
        // SAFETY: CNContactFetchRequest's designated initializer takes an array of key descriptors (NSStrings).
        let request: Retained<AnyObject> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![request_class, alloc];
            msg_send![allocated, initWithKeysToFetch: &*keys]
        };
        let found: Arc<Mutex<Found>> = Arc::default();
        let sink = found.clone();
        let visit = RcBlock::new(move |contact: *mut AnyObject, stop: *mut Bool| {
            // SAFETY: Contacts passes a live CNContact for the duration of the call.
            let Some(contact) = (unsafe { contact.as_ref() }) else { return };
            let Ok(mut state) = sink.lock() else { return };
            let (out, seen, count) = &mut *state;
            *count += 1;
            if *count > MAX_CONTACTS {
                if !stop.is_null() {
                    // SAFETY: `stop` points at a BOOL Contacts reads after the block returns.
                    unsafe { *stop = Bool::YES };
                }
                return;
            }
            autoreleasepool(|_| {
                // SAFETY: each getter returns an NSString (possibly empty) for a fetched key.
                let given = text(contact, |c| unsafe { msg_send![c, givenName] });
                let family = text(contact, |c| unsafe { msg_send![c, familyName] });
                let nickname = text(contact, |c| unsafe { msg_send![c, nickname] });
                let company = text(contact, |c| unsafe { msg_send![c, organizationName] });
                from_contact(&given, &family, &nickname, &company, out, seen);
            });
        });
        // SAFETY: -enumerateContactsWithFetchRequest:error:usingBlock: runs the
        // block for each contact before it returns; a null error pointer is allowed.
        let ok: Bool = unsafe { msg_send![store, enumerateContactsWithFetchRequest: &*request, error: std::ptr::null_mut::<*mut AnyObject>(), usingBlock: &*visit] };
        let state = found.lock().map_err(|_| unreadable())?;
        if !ok.as_bool() && state.0.is_empty() {
            return Err(unreadable());
        }
        Ok(state.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_contact_gives_its_person_nickname_and_company() {
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        from_contact("Robert", "Lee", "Bobby", "Figment  Studio", &mut out, &mut seen);
        from_contact(" Ashlee ", "Smith", "", "", &mut out, &mut seen);
        from_contact("", "", "", "Figment Studio", &mut out, &mut seen);
        from_contact("", "", "", "", &mut out, &mut seen);
        from_contact("+1 555 0100", "", "", "", &mut out, &mut seen);
        let got: Vec<(&str, &str, Option<&str>)> = out.iter().map(|k| (k.kind.as_str(), k.name.as_str(), k.detail.as_deref())).collect();
        assert_eq!(got, vec![("person", "Robert Lee", None), ("person", "Bobby", Some("Robert Lee")), ("word", "Figment Studio", None), ("person", "Ashlee Smith", None),]);
    }
}
