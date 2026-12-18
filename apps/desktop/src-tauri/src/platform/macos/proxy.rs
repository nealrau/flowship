//! The proxy macOS would use for an address, from System Settings, Network,
//! Proxies: HTTP, HTTPS, SOCKS, the bypass list, a PAC file by address or by
//! auto-discovery, or one written into a device profile. CFNetwork's
//! documented functions do all of it; a PAC file's script runs in the system's
//! own sandbox for it, never in FlowShip.
//!
//! An answer is kept for `KEEP` per host and dropped when the system's proxy
//! settings change. A PAC file that does not answer within `PAC_LIMIT` means a
//! direct connection this time, and is tried again after `RETRY`.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFEqual, CFRelease, CFRetain, CFType, CFTypeRef, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::runloop::{CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRemoveSource, CFRunLoopRunInMode, CFRunLoopSourceRef, CFRunLoopStop, kCFRunLoopDefaultMode};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::{CFURL, CFURLRef};

const KEEP: Duration = Duration::from_secs(10 * 60);
const RETRY: Duration = Duration::from_secs(30);
const PAC_LIMIT: Duration = Duration::from_millis(2_500);
/// Hosts remembered at most.
const MOST: usize = 64;

#[repr(C)]
struct StreamClientContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

type PacResult = unsafe extern "C" fn(client: *mut c_void, proxies: CFArrayRef, error: CFTypeRef);

#[link(name = "CFNetwork", kind = "framework")]
unsafe extern "C" {
    fn CFNetworkCopySystemProxySettings() -> CFDictionaryRef;
    fn CFNetworkCopyProxiesForURL(url: CFURLRef, settings: CFDictionaryRef) -> CFArrayRef;
    fn CFNetworkExecuteProxyAutoConfigurationURL(pac: CFURLRef, target: CFURLRef, done: PacResult, context: *mut StreamClientContext) -> CFRunLoopSourceRef;
    fn CFNetworkExecuteProxyAutoConfigurationScript(script: CFStringRef, target: CFURLRef, done: PacResult, context: *mut StreamClientContext) -> CFRunLoopSourceRef;
    static kCFProxyTypeKey: CFStringRef;
    static kCFProxyHostNameKey: CFStringRef;
    static kCFProxyPortNumberKey: CFStringRef;
    static kCFProxyAutoConfigurationURLKey: CFStringRef;
    static kCFProxyAutoConfigurationJavaScriptKey: CFStringRef;
    static kCFProxyTypeNone: CFStringRef;
    static kCFProxyTypeHTTP: CFStringRef;
    static kCFProxyTypeHTTPS: CFStringRef;
    static kCFProxyTypeSOCKS: CFStringRef;
    static kCFProxyTypeAutoConfigurationURL: CFStringRef;
    static kCFProxyTypeAutoConfigurationJavaScript: CFStringRef;
}

/// One way the system offers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Way {
    Direct,
    Proxy(String),
    /// A PAC file at this address.
    PacUrl(String),
    /// A PAC file's own text (a device profile can carry one).
    PacScript(String),
    /// A kind this connection cannot use (FTP).
    Other,
}

type Entry = CFDictionary<CFString, CFType>;

/// The ways in `proxies`, in the system's order.
///
/// # Safety
/// `proxies` must be a live CFArray of CFDictionaries, as CFNetwork returns.
unsafe fn ways(proxies: &CFArray<CFType>) -> Vec<Way> {
    // SAFETY: CFNetwork's constants are immortal CFStrings.
    let key = |k: CFStringRef| unsafe { CFString::wrap_under_get_rule(k) };
    proxies
        .iter()
        .map(|item| {
            // SAFETY: each item is a CFDictionary keyed by CFString (CFNetwork's documentation); the get rule adds a retain.
            let entry: Entry = unsafe { CFDictionary::wrap_under_get_rule(item.as_CFTypeRef().cast()) };
            let Some(kind) = entry.find(key(unsafe { kCFProxyTypeKey })).map(|k| k.as_CFTypeRef()) else { return Way::Other };
            // SAFETY: two live CF objects.
            let is = |want: CFStringRef| unsafe { CFEqual(kind, want.cast()) != 0 };
            let words = |k: CFStringRef| entry.find(key(k)).and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string()).filter(|s| !s.is_empty());
            // SAFETY: reads CFNetwork's constants.
            unsafe {
                if is(kCFProxyTypeNone) {
                    return Way::Direct;
                }
                if is(kCFProxyTypeAutoConfigurationURL) {
                    let url = entry.find(key(kCFProxyAutoConfigurationURLKey)).and_then(|v| v.downcast::<CFURL>()).map(|u| u.get_string().to_string());
                    return url.map_or(Way::Other, Way::PacUrl);
                }
                if is(kCFProxyTypeAutoConfigurationJavaScript) {
                    return words(kCFProxyAutoConfigurationJavaScriptKey).map_or(Way::Other, Way::PacScript);
                }
                let scheme = if is(kCFProxyTypeHTTP) || is(kCFProxyTypeHTTPS) {
                    // Both are reached over plain HTTP; the request to an https address goes through a tunnel, still encrypted end to end.
                    "http"
                } else if is(kCFProxyTypeSOCKS) {
                    // The proxy looks the name up, as macOS does.
                    "socks5h"
                } else {
                    return Way::Other;
                };
                let Some(host) = words(kCFProxyHostNameKey) else { return Way::Other };
                let port = entry.find(key(kCFProxyPortNumberKey)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i32()).and_then(|p| u16::try_from(p).ok());
                Way::Proxy(address(scheme, &host, port))
            }
        })
        .collect()
}

/// "http://proxy.school.edu:8080"; an IPv6 host in brackets; the usual port when none is set.
fn address(scheme: &str, host: &str, port: Option<u16>) -> String {
    let port = port.filter(|p| *p != 0).unwrap_or(if scheme == "http" { 80 } else { 1080 });
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
    format!("{scheme}://{host}:{port}")
}

/// The first way this connection can use: a proxy, or None for direct.
fn first(ways: &[Way]) -> Option<String> {
    ways.iter().find_map(|w| match w {
        Way::Direct => Some(None),
        Way::Proxy(p) => Some(Some(p.clone())),
        Way::PacUrl(_) | Way::PacScript(_) | Way::Other => None,
    })?
}

/// What a PAC file answers for `target`; None when it did not in time. Runs a run loop on this thread, so it gets a thread of its own.
fn run_pac(way: &Way, target: &str) -> Option<Vec<Way>> {
    struct Answer {
        ways: Option<Vec<Way>>,
        done: bool,
    }
    unsafe extern "C" fn done(client: *mut c_void, proxies: CFArrayRef, _error: CFTypeRef) {
        // SAFETY: `client` is the Answer on the stack of the call below, which runs this run loop until `done`.
        let answer = unsafe { &mut *client.cast::<Answer>() };
        answer.done = true;
        if !proxies.is_null() {
            // SAFETY: a live array owned by the caller; the get rule adds a retain.
            answer.ways = Some(unsafe { ways(&CFArray::wrap_under_get_rule(proxies)) });
        }
        // SAFETY: stops this thread's own run loop.
        unsafe { CFRunLoopStop(CFRunLoopGetCurrent()) };
    }
    let target = url(target)?;
    let mut answer = Box::new(Answer { ways: None, done: false });
    let mut context = StreamClientContext { version: 0, info: ptr::from_mut(answer.as_mut()).cast(), retain: ptr::null(), release: ptr::null(), copy_description: ptr::null() };
    // SAFETY: live objects for the call; the context is copied, and `info` outlives the source, which is removed and released below.
    let source = unsafe {
        match way {
            Way::PacUrl(pac) => CFNetworkExecuteProxyAutoConfigurationURL(url(pac)?.as_concrete_TypeRef(), target.as_concrete_TypeRef(), done, &mut context),
            Way::PacScript(script) => CFNetworkExecuteProxyAutoConfigurationScript(CFString::new(script).as_concrete_TypeRef(), target.as_concrete_TypeRef(), done, &mut context),
            _ => return None,
        }
    };
    if source.is_null() {
        return None;
    }
    let until = Instant::now() + PAC_LIMIT;
    // SAFETY: this thread's own run loop; the source is live until released here, after which `done` cannot run.
    unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRetain(source as CFTypeRef);
        CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);
        while !ptr::read_volatile(&answer.done) && Instant::now() < until {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, 1);
        }
        CFRunLoopRemoveSource(run_loop, source, kCFRunLoopDefaultMode);
        core_foundation::runloop::CFRunLoopSourceInvalidate(source);
        CFRelease(source as CFTypeRef);
        CFRelease(source as CFTypeRef);
    }
    answer.ways.take()
}

fn url(text: &str) -> Option<CFURL> {
    use core_foundation::base::kCFAllocatorDefault;
    let text = CFString::new(text);
    // SAFETY: a live CFString; the result is owned (create rule) or null.
    unsafe {
        let raw = core_foundation::url::CFURLCreateWithString(kCFAllocatorDefault, text.as_concrete_TypeRef(), ptr::null());
        (!raw.is_null()).then(|| CFURL::wrap_under_create_rule(raw))
    }
}

/// The system's proxy settings now.
fn settings() -> Option<CFDictionary> {
    // SAFETY: an owned dictionary (copy rule), or null.
    unsafe {
        let raw = CFNetworkCopySystemProxySettings();
        (!raw.is_null()).then(|| CFDictionary::wrap_under_create_rule(raw))
    }
}

struct Known {
    proxy: Option<String>,
    until: Instant,
    /// The settings the answer came from, to see when they changed.
    from: usize,
}

static KNOWN: Mutex<Option<HashMap<String, Known>>> = Mutex::new(None);

pub(crate) fn proxy_for(target: &str) -> Option<String> {
    let host = target.split("://").nth(1).unwrap_or(target).split(['/', '?']).next().unwrap_or_default().to_ascii_lowercase();
    let settings = settings()?;
    // SAFETY: a live dictionary.
    let from = unsafe { core_foundation::base::CFHash(settings.as_CFTypeRef()) };
    let scheme = target.split("://").next().unwrap_or("https");
    let key = format!("{scheme}://{host}");
    {
        let known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(k) = known.as_ref().and_then(|m| m.get(&key)).filter(|k| k.from == from && Instant::now() < k.until) {
            return k.proxy.clone();
        }
    }
    // The scheme and host only: a PAC script never sees what is asked for.
    let asked = format!("{key}/");
    let (proxy, keep) = resolve(&asked, &settings);
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    let map = known.get_or_insert_with(HashMap::new);
    if map.len() >= MOST {
        map.clear();
    }
    map.insert(key, Known { proxy: proxy.clone(), until: Instant::now() + keep, from });
    proxy
}

fn resolve(target: &str, settings: &CFDictionary) -> (Option<String>, Duration) {
    let Some(address) = url(target) else { return (None, RETRY) };
    // SAFETY: live objects; the result is owned (copy rule) or null.
    let offered = unsafe {
        let raw = CFNetworkCopyProxiesForURL(address.as_concrete_TypeRef(), settings.as_concrete_TypeRef());
        if raw.is_null() {
            return (None, RETRY);
        }
        ways(&CFArray::wrap_under_create_rule(raw))
    };
    let Some(pac) = offered.iter().find(|w| matches!(w, Way::PacUrl(_) | Way::PacScript(_))).cloned() else { return (first(&offered), KEEP) };
    let (tx, rx) = std::sync::mpsc::channel();
    let target = target.to_string();
    let spawned = std::thread::Builder::new().name("flowship-pac".into()).spawn(move || {
        let _ = tx.send(run_pac(&pac, &target));
    });
    let answer = spawned.ok().and_then(|_| rx.recv_timeout(PAC_LIMIT + Duration::from_millis(300)).ok()).flatten();
    match answer {
        Some(ways) => (first(&ways), KEEP),
        None => {
            log::info!("net: the network's proxy file did not answer; connecting without it for now");
            (first(&offered), RETRY)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_addresses() {
        assert_eq!(address("http", "proxy.school.edu", Some(8080)), "http://proxy.school.edu:8080");
        assert_eq!(address("http", "proxy", None), "http://proxy:80");
        assert_eq!(address("socks5h", "10.0.0.1", Some(0)), "socks5h://10.0.0.1:1080");
        assert_eq!(address("http", "fe80::1", Some(3128)), "http://[fe80::1]:3128");
    }

    #[test]
    fn the_first_usable_way_wins() {
        let p = Way::Proxy("http://a:1".into());
        assert_eq!(first(&[Way::Other, p.clone(), Way::Direct]), Some("http://a:1".into()));
        assert_eq!(first(&[Way::Direct, p]), None);
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn a_pac_script_is_run_by_the_system() {
        // Runs the way a network's PAC file runs, with the script given here instead of fetched.
        let script = r#"function FindProxyForURL(url, host) { if (dnsDomainIs(host, ".example.com")) return "PROXY proxy.test:3128; DIRECT"; return "DIRECT"; }"#;
        let ask = |target: &str| {
            let (pac, target) = (Way::PacScript(script.into()), target.to_string());
            std::thread::spawn(move || run_pac(&pac, &target)).join().unwrap()
        };
        assert_eq!(ask("https://api.example.com/").map(|w| first(&w)), Some(Some("http://proxy.test:3128".into())));
        assert_eq!(ask("https://elsewhere.org/").map(|w| first(&w)), Some(None));
    }

    #[test]
    fn this_macs_own_settings_give_an_answer() {
        // Whatever this Mac uses, the second answer is the first one, kept.
        let a = proxy_for("https://example.com/path?with=words");
        assert_eq!(proxy_for("https://example.com/other"), a);
    }
}
