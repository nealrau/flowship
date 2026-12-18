//! A small, owned wrapper over the Accessibility (AX) C API.
//!
//! [`AxElement`] owns one retain of an `AXUIElementRef`. [`AxReader`] performs
//! attribute reads under a shared time budget: once the target app fails to
//! answer (`kAXErrorCannotComplete`) or the deadline passes, every further read
//! returns `None` at once, so a hung app cannot stall FlowShip. A process-wide
//! messaging timeout of 0.25 s bounds each single request.
//!
//! The AX API is safe to call from any thread; FlowShip calls it from worker
//! threads, never from the key tap callback.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::sync::Once;
use std::time::{Duration, Instant};

use accessibility_sys::{
    AXUIElementCopyAttributeValue, AXUIElementCopyAttributeValues, AXUIElementCopyParameterizedAttributeValue, AXUIElementCreateApplication, AXUIElementCreateSystemWide, AXUIElementGetPid,
    AXUIElementGetTypeID, AXUIElementIsAttributeSettable, AXUIElementRef, AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout, AXValueCreate, AXValueGetTypeID, AXValueGetValue, AXValueRef,
    kAXErrorCannotComplete, kAXErrorSuccess, kAXValueTypeCFRange,
};
use core_foundation::array::{CFArrayGetCount, CFArrayGetValueAtIndex, CFArrayRef};
use core_foundation::base::{CFEqual, CFGetTypeID, CFRange, CFRelease, CFRetain, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringGetCharacters, CFStringGetLength};
use core_foundation::url::CFURL;

use super::ffi;

/// Process-wide timeout for a single AX request.
const MESSAGING_TIMEOUT_SECONDS: f32 = 0.25;

static GLOBAL_TIMEOUT: Once = Once::new();

/// True when any process has Secure Event Input enabled (a password field is
/// focused somewhere, or Terminal's Secure Keyboard Entry is on).
pub(crate) fn secure_input_enabled() -> bool {
    // SAFETY: plain query without arguments.
    unsafe { ffi::IsSecureEventInputEnabled() != 0 }
}

/// An owned (+1) `AXUIElementRef`.
pub(crate) struct AxElement(AXUIElementRef);

// SAFETY: AXUIElement is an immutable CF object and the AX API may be used from
// any thread.
unsafe impl Send for AxElement {}

impl Drop for AxElement {
    fn drop(&mut self) {
        // SAFETY: we own exactly one retain of a non-null element.
        unsafe { CFRelease(self.0 as CFTypeRef) };
    }
}

impl Clone for AxElement {
    fn clone(&self) -> Self {
        // SAFETY: the element is live; the clone owns the new retain.
        unsafe { CFRetain(self.0 as CFTypeRef) };
        Self(self.0)
    }
}

impl AxElement {
    /// Takes ownership of a +1 reference (create or copy rule). Never one of
    /// FlowShip's own elements: requests to them run in this process on the
    /// calling thread, and WebKit stops the app off the main thread (D89).
    fn from_owned(raw: AXUIElementRef) -> Option<Self> {
        if raw.is_null() {
            return None;
        }
        let mut pid = 0;
        // SAFETY: a live element, valid out pointer.
        let err = unsafe { AXUIElementGetPid(raw, &mut pid) };
        if err == kAXErrorSuccess && pid > 0 && i64::from(pid) == i64::from(std::process::id()) {
            // SAFETY: we own exactly this one retain and give it up.
            unsafe { CFRelease(raw as CFTypeRef) };
            return None;
        }
        Some(Self(raw))
    }

    pub(crate) fn system_wide() -> Option<Self> {
        // SAFETY: creates a new reference that we own.
        let element = Self::from_owned(unsafe { AXUIElementCreateSystemWide() })?;
        GLOBAL_TIMEOUT.call_once(|| {
            // SAFETY: on the system-wide element this sets the process-wide timeout.
            unsafe { AXUIElementSetMessagingTimeout(element.0, MESSAGING_TIMEOUT_SECONDS) };
        });
        Some(element)
    }

    pub(crate) fn application(pid: i32) -> Option<Self> {
        if pid <= 0 {
            return None;
        }
        // SAFETY: creates a new reference that we own.
        Self::from_owned(unsafe { AXUIElementCreateApplication(pid) })
    }

    pub(crate) fn same_as(&self, other: &AxElement) -> bool {
        // SAFETY: both references are live CF objects.
        unsafe { CFEqual(self.0 as CFTypeRef, other.0 as CFTypeRef) != 0 }
    }

    pub(crate) fn is_settable(&self, attribute: &str) -> bool {
        let name = CFString::new(attribute);
        let mut settable: u8 = 0;
        // SAFETY: live element, live CFString, valid out pointer.
        let err = unsafe { AXUIElementIsAttributeSettable(self.0, name.as_concrete_TypeRef(), &mut settable) };
        err == kAXErrorSuccess && settable != 0
    }

    pub(crate) fn set_string(&self, attribute: &str, value: &str) -> bool {
        let name = CFString::new(attribute);
        let value = CFString::new(value);
        // SAFETY: live element and CF objects; AX copies the value.
        let err = unsafe { AXUIElementSetAttributeValue(self.0, name.as_concrete_TypeRef(), value.as_CFTypeRef()) };
        err == kAXErrorSuccess
    }

    /// Sets a `CFRange` attribute, such as `AXSelectedTextRange`.
    pub(crate) fn set_range(&self, attribute: &str, location: usize, length: usize) -> bool {
        let (Ok(location), Ok(length)) = (isize::try_from(location), isize::try_from(length)) else { return false };
        let name = CFString::new(attribute);
        let range = CFRange { location, length };
        // SAFETY: AXValueCreate copies the range and gives a +1 reference, released below.
        let value = unsafe { AXValueCreate(kAXValueTypeCFRange, (&raw const range).cast::<c_void>()) };
        if value.is_null() {
            return false;
        }
        // SAFETY: live element, name and value; AX copies the value, and our reference is released once.
        unsafe {
            let err = AXUIElementSetAttributeValue(self.0, name.as_concrete_TypeRef(), value as CFTypeRef);
            CFRelease(value as CFTypeRef);
            err == kAXErrorSuccess
        }
    }

    pub(crate) fn set_bool(&self, attribute: &str, value: bool) -> bool {
        let name = CFString::new(attribute);
        let value = CFBoolean::from(value);
        // SAFETY: live element and CF objects; AX copies the value.
        let err = unsafe { AXUIElementSetAttributeValue(self.0, name.as_concrete_TypeRef(), value.as_CFTypeRef()) };
        err == kAXErrorSuccess
    }
}

/// Attribute reads under a shared deadline (see module docs).
pub(crate) struct AxReader {
    deadline: Instant,
    dead: Cell<bool>,
}

impl AxReader {
    pub(crate) fn new(budget: Duration) -> Self {
        Self { deadline: Instant::now() + budget, dead: Cell::new(false) }
    }

    pub(crate) fn alive(&self) -> bool {
        !self.dead.get() && Instant::now() < self.deadline
    }

    fn note_error(&self, err: i32) {
        if err == kAXErrorCannotComplete {
            self.dead.set(true);
        }
    }

    fn copy(&self, element: &AxElement, attribute: &str) -> Option<CFType> {
        if !self.alive() {
            return None;
        }
        let name = CFString::new(attribute);
        let mut value: CFTypeRef = ptr::null();
        // SAFETY: live element and name; on success `value` is a +1 reference.
        let err = unsafe { AXUIElementCopyAttributeValue(element.0, name.as_concrete_TypeRef(), &mut value) };
        if err != kAXErrorSuccess {
            self.note_error(err);
            return None;
        }
        if value.is_null() {
            return None;
        }
        // SAFETY: `value` is a non-null +1 reference that we now own.
        Some(unsafe { CFType::wrap_under_create_rule(value) })
    }

    /// True when the attribute has a non-null value.
    pub(crate) fn exists(&self, element: &AxElement, attribute: &str) -> bool {
        self.copy(element, attribute).is_some()
    }

    pub(crate) fn string(&self, element: &AxElement, attribute: &str) -> Option<String> {
        self.copy(element, attribute)?.downcast::<CFString>().map(|s| s.to_string())
    }

    /// The attribute as UTF-16 code units, if it is a string of at most `cap` units.
    pub(crate) fn utf16(&self, element: &AxElement, attribute: &str, cap: usize) -> Option<Vec<u16>> {
        let value = self.copy(element, attribute)?.downcast::<CFString>()?;
        cfstring_utf16(&value, cap)
    }

    /// True when the attribute is absent or holds a string (not a number or bool).
    pub(crate) fn is_text_or_absent(&self, element: &AxElement, attribute: &str) -> bool {
        match self.copy(element, attribute) {
            None => true,
            Some(value) => value.instance_of::<CFString>(),
        }
    }

    pub(crate) fn boolean(&self, element: &AxElement, attribute: &str) -> Option<bool> {
        let value = self.copy(element, attribute)?;
        if let Some(b) = value.downcast::<CFBoolean>() {
            return Some(bool::from(b));
        }
        value.downcast::<CFNumber>().and_then(|n| n.to_i64()).map(|n| n != 0)
    }

    pub(crate) fn count(&self, element: &AxElement, attribute: &str) -> Option<usize> {
        let n = self.copy(element, attribute)?.downcast::<CFNumber>()?.to_i64()?;
        usize::try_from(n).ok()
    }

    pub(crate) fn element(&self, element: &AxElement, attribute: &str) -> Option<AxElement> {
        let value = self.copy(element, attribute)?;
        let raw = value.as_CFTypeRef();
        // SAFETY: `raw` is live while `value` is held.
        if unsafe { CFGetTypeID(raw) != AXUIElementGetTypeID() } {
            return None;
        }
        // SAFETY: take our own retain; `value` releases its own on drop.
        unsafe { CFRetain(raw) };
        AxElement::from_owned(raw as AXUIElementRef)
    }

    /// A `CFRange` attribute (such as `AXSelectedTextRange`) as `(location, length)`.
    pub(crate) fn range(&self, element: &AxElement, attribute: &str) -> Option<(usize, usize)> {
        let value = self.copy(element, attribute)?;
        let raw = value.as_CFTypeRef();
        // SAFETY: `raw` is live while `value` is held.
        if unsafe { CFGetTypeID(raw) != AXValueGetTypeID() } {
            return None;
        }
        let mut range = CFRange { location: 0, length: 0 };
        // SAFETY: `raw` is an AXValue; `range` is a properly sized out buffer.
        let ok = unsafe { AXValueGetValue(raw as AXValueRef, kAXValueTypeCFRange, (&raw mut range).cast::<c_void>()) };
        if !ok {
            return None;
        }
        Some((usize::try_from(range.location).ok()?, usize::try_from(range.length).ok()?))
    }

    /// A URL-valued attribute (`AXURL`, `AXDocument`) as a string.
    pub(crate) fn url(&self, element: &AxElement, attribute: &str) -> Option<String> {
        let value = self.copy(element, attribute)?;
        if let Some(url) = value.downcast::<CFURL>() {
            return Some(url.get_string().to_string());
        }
        value.downcast::<CFString>().map(|s| s.to_string())
    }

    /// `AXStringForRange` for `(location, length)` in UTF-16 units.
    pub(crate) fn string_for_range_utf16(&self, element: &AxElement, location: usize, length: usize, cap: usize) -> Option<Vec<u16>> {
        if !self.alive() {
            return None;
        }
        let range = CFRange { location: isize::try_from(location).ok()?, length: isize::try_from(length).ok()? };
        // SAFETY: AXValueCreate copies the range; we own the +1 result.
        let parameter = unsafe { AXValueCreate(kAXValueTypeCFRange, (&raw const range).cast()) };
        if parameter.is_null() {
            return None;
        }
        let name = CFString::new("AXStringForRange");
        let mut result: CFTypeRef = ptr::null();
        // SAFETY: live element, name and parameter; on success `result` is +1.
        let err = unsafe {
            let err = AXUIElementCopyParameterizedAttributeValue(element.0, name.as_concrete_TypeRef(), parameter as CFTypeRef, &mut result);
            CFRelease(parameter as CFTypeRef);
            err
        };
        if err != kAXErrorSuccess || result.is_null() {
            self.note_error(err);
            return None;
        }
        // SAFETY: non-null +1 reference that we now own.
        let value = unsafe { CFType::wrap_under_create_rule(result) };
        cfstring_utf16(&value.downcast::<CFString>()?, cap)
    }

    /// Up to `max` children (`AXChildren`), without copying the whole list.
    pub(crate) fn children(&self, element: &AxElement, max: usize) -> Vec<AxElement> {
        let mut out = Vec::new();
        if !self.alive() || max == 0 {
            return out;
        }
        let name = CFString::new("AXChildren");
        let mut array: CFArrayRef = ptr::null();
        // SAFETY: live element and name; on success `array` is a +1 CFArray.
        let err = unsafe { AXUIElementCopyAttributeValues(element.0, name.as_concrete_TypeRef(), 0, isize::try_from(max).unwrap_or(isize::MAX), &mut array) };
        if err != kAXErrorSuccess || array.is_null() {
            self.note_error(err);
            return out;
        }
        // SAFETY: `array` is a live CFArray we own; items follow the get rule,
        // so each kept item gets its own retain before the array is released.
        unsafe {
            let count = CFArrayGetCount(array).max(0);
            for index in 0..count {
                let item = CFArrayGetValueAtIndex(array, index);
                if !item.is_null() && CFGetTypeID(item) == AXUIElementGetTypeID() {
                    CFRetain(item);
                    if let Some(child) = AxElement::from_owned(item as AXUIElementRef) {
                        out.push(child);
                    }
                }
            }
            CFRelease(array as CFTypeRef);
        }
        out
    }
}

/// Copies a CFString's UTF-16 code units, refusing strings longer than `cap`.
fn cfstring_utf16(string: &CFString, cap: usize) -> Option<Vec<u16>> {
    let raw = string.as_concrete_TypeRef();
    // SAFETY: `raw` is a live CFString.
    let length = usize::try_from(unsafe { CFStringGetLength(raw) }).ok()?;
    if length > cap {
        return None;
    }
    let mut units = vec![0u16; length];
    if length > 0 {
        let range = CFRange { location: 0, length: isize::try_from(length).ok()? };
        // SAFETY: `units` holds exactly `length` code units.
        unsafe { CFStringGetCharacters(raw, range, units.as_mut_ptr()) };
    }
    Some(units)
}
