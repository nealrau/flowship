//! Flow's live view during a screen task (Agent speed, See).
//!
//! While a task runs, the Swift helper keeps a low-rate stream of the window
//! Flow works in (`screen.liveStart`, about 3 frames a second, already scaled
//! to the window picture `perceive::View`), and only its newest frame, in
//! memory. A picture goes to the model only when it adds something
//! (`attach`): the accessibility text covers the window poorly (a canvas, a
//! game, a remote screen, a page with few elements), or the window looks
//! meaningfully different from the last picture the model got. Otherwise the
//! model reads the compact text alone.
//!
//! Privacy: frames never leave the Mac except to the model provider the user
//! configured, like `look`. None is sent while a password field has the
//! keyboard or a password app is in front (`private_now`). Without Screen
//! Recording, Flow works from the text and says so once. The stream ends with
//! the task (`stop`).

use crate::uia::perceive::{Coverage, View};
use serde_json::{Value, json};
use std::time::Duration;

/// Frames a second the stream delivers.
pub const FPS: f64 = 3.0;
/// JPEG quality of a frame sent to the model.
pub const QUALITY: f64 = 0.6;
/// Bits of the 64-bit difference hash that must differ for a frame to count as changed.
pub const CHANGED_BITS: u32 = 10;
/// How long a turn waits for a frame taken after the last action.
const FRESH_WAIT: Duration = Duration::from_millis(350);

/// Why a frame goes along with a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The text covers the window poorly.
    PoorText,
    /// The window looks meaningfully different from the last picture sent.
    Changed,
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Why::PoorText => "the text covers little of this window",
            Why::Changed => "the window looks different from the last picture",
        }
    }
}

/// Whether the newest frame goes to the model with this turn.
pub fn attach(private: bool, coverage: Coverage, hash: u64, last_sent: Option<u64>) -> Option<Why> {
    if private {
        return None;
    }
    if coverage.poor() {
        return Some(Why::PoorText);
    }
    match last_sent {
        Some(before) if (before ^ hash).count_ones() >= CHANGED_BITS => Some(Why::Changed),
        _ => None,
    }
}

/// A password field has the keyboard (Secure Event Input), or a password app is the one Flow works in.
pub fn private_now(secure_input: bool, app: &str, bundle_id: &str) -> bool {
    secure_input || flowship_core::ui_risk::is_password_app(app, bundle_id)
}

/// One frame from the helper.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub mime: String,
    pub data: String,
    pub width: u32,
    pub height: u32,
    pub hash: u64,
}

/// Reads `screen.liveFrame`'s answer.
pub fn parse_frame(v: &Value) -> Option<Frame> {
    Some(Frame {
        mime: v.get("mime_type")?.as_str()?.to_string(),
        data: v.get("data")?.as_str()?.to_string(),
        width: u32::try_from(v.get("width")?.as_u64()?).ok()?,
        height: u32::try_from(v.get("height")?.as_u64()?).ok()?,
        hash: u64::from_str_radix(v.get("hash")?.as_str()?, 16).ok()?,
    })
}

/// The blocks that carry a frame to the model, after a turn's results: the
/// line (starting with `tokens::LIVE_TAG`, so old ones can be dropped) and the picture.
pub fn blocks(app: &str, frame: &Frame, why: Why) -> Vec<Value> {
    vec![
        json!({ "type": "text", "text": format!("{} {app}, picture {}x{} ({}). Its pixels are the coordinates of click_at, drag, scroll_at and hover, and of the @x,y places in the text.", crate::code::tokens::LIVE_TAG, frame.width, frame.height, why.words()) }),
        json!({ "type": "image", "source": { "type": "base64", "media_type": frame.mime, "data": frame.data } }),
    ]
}

/// One task's live view.
#[derive(Default)]
pub struct Live {
    /// Off for a model that reads text only, without Screen Recording, or after the helper failed.
    pub off: bool,
    /// The line about Screen Recording was said.
    pub said: bool,
    /// The hash of the last frame sent to the model.
    pub last_sent: Option<u64>,
    /// The stream points at this app's window (pid).
    pub pid: Option<i32>,
}

impl Live {
    /// The newest frame of `pid`'s window at `window` (screen points), taken at most `since` ago when one comes
    /// in time. Starts or moves the stream as needed. Errors are short codes for the log.
    pub async fn frame(&mut self, engine: &crate::engine::Engine, pid: i32, window: [f64; 4], since: Duration) -> Result<Frame, String> {
        let view = View::of_window(window, crate::uia::perceive::LONG_EDGE);
        let started = engine
            .request("screen.liveStart", json!({ "pid": pid, "frame": window, "width": view.size.0, "height": view.size.1, "fps": FPS }), Duration::from_secs(5))
            .await
            .map_err(|e| e.code().to_string())?;
        self.pid = Some(pid);
        let max_age = since.as_millis().min(60_000) as u64;
        // A stream that just started or moved has no frame yet: give it a little longer.
        let wait = if started.get("changed").and_then(Value::as_bool).unwrap_or(false) { FRESH_WAIT * 2 } else { FRESH_WAIT };
        let v = engine
            .request("screen.liveFrame", json!({ "maxAgeMs": max_age, "waitMs": wait.as_millis() as u64, "quality": QUALITY }), Duration::from_secs(5))
            .await
            .map_err(|e| e.code().to_string())?;
        parse_frame(&v).ok_or_else(|| "bad_frame".to_string())
    }
}

/// Ends the stream and drops its frame (the end of a task).
pub async fn stop(engine: &crate::engine::Engine) {
    let _ = engine.request("screen.liveStop", json!({}), Duration::from_secs(3)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Coverage {
        Coverage { controls: 12, texts: 20, opaque: false }
    }

    #[test]
    fn skydive_see_pictures_go_only_when_they_add_something() {
        // A window the text covers well: no picture, the first turn or the tenth.
        assert_eq!(attach(false, good(), 0xFFFF, None), None);
        assert_eq!(attach(false, good(), 0xFFFF, Some(0xFFFE)), None, "one bit is noise (a blinking caret)");
        // It changed a lot since the last picture the model got.
        assert_eq!(attach(false, good(), 0xFFFF_0000, Some(0x0000_FFFF)), Some(Why::Changed));
        // A canvas or a game: the text says little, so a picture goes.
        assert_eq!(attach(false, Coverage { controls: 1, texts: 0, opaque: true }, 0, None), Some(Why::PoorText));
        assert_eq!(attach(false, Coverage { controls: 2, texts: 1, opaque: false }, 0, None), Some(Why::PoorText));
        // Never while a password field has the keyboard or a password app is in front.
        assert_eq!(attach(true, Coverage { controls: 0, texts: 0, opaque: true }, 1, Some(0)), None);
        assert!(private_now(true, "Safari", "com.apple.Safari"));
        assert!(private_now(false, "1Password", ""));
        assert!(!private_now(false, "TextEdit", "com.apple.TextEdit"));
    }

    #[test]
    fn skydive_see_frames_are_read_and_carried_with_their_line() {
        let v = json!({ "mime_type": "image/jpeg", "data": "QUJD", "width": 1024, "height": 640, "hash": "ff00ff00ff00ff00", "ageMs": 12 });
        let frame = parse_frame(&v).unwrap();
        assert_eq!((frame.width, frame.height, frame.hash), (1024, 640, 0xff00_ff00_ff00_ff00));
        assert_eq!(parse_frame(&json!({ "data": "x" })), None);
        let b = blocks("Safari window \"Inbox\"", &frame, Why::PoorText);
        assert!(b[0]["text"].as_str().unwrap().starts_with(crate::code::tokens::LIVE_TAG), "old ones can be found and dropped");
        assert!(b[0]["text"].as_str().unwrap().contains("picture 1024x640"));
        assert_eq!(b[1]["type"], "image");
        assert_eq!(b[1]["source"]["media_type"], "image/jpeg");
    }
}
