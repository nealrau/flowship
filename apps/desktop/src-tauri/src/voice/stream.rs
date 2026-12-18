//! Speaking a reply while it is still being written (Agent speed). The task
//! hands over each whole sentence as the model writes it
//! (`flowship_core::spoken::Sentences`), so Flow starts talking about one
//! sentence after the first words arrive, not after the whole reply and the
//! end of the task. Sentences are said in order, one utterance after the
//! other, never cutting each other off. The next one is made while the one
//! before is being said and follows it with no gap; the Mac voice, which
//! cannot be queued that way, takes them one at a time. Sentences that came
//! meanwhile go together as the next.
//!
//! The reply the run gives at the end (`super::say_reply`) is not said again
//! when the stream already said it; otherwise it is said after the stream.
//! Anything that stops Flow talking (Esc, Stop, the person talking over it,
//! dictation, `super::stop`) ends the stream: nothing of it is said after.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// About one breath, a little more than a closing reply (`runtime::REPLY_CHARS`), since it may open with a line of what Flow is doing.
pub const BUDGET: usize = 300;
/// How often a sentence being said is checked for its end.
const POLL: Duration = Duration::from_millis(25);
/// How many utterances are made ahead of the one being heard.
const AHEAD: usize = 2;
/// No one sentence holds the stream longer than this.
const LONGEST: Duration = Duration::from_secs(45);
/// Streams of tasks long over are forgotten.
const KEEP: Duration = Duration::from_secs(15 * 60);

struct Stream {
    /// When the task started, for "first words spoken N ms after the request".
    began: Instant,
    queue: VecDeque<String>,
    running: bool,
    /// Everything said so far, to know whether the closing reply was already said.
    spoken: String,
    /// `STOPS` when the stream opened: any stop since ends it.
    stops: u64,
}

static STREAMS: LazyLock<Mutex<HashMap<String, Stream>>> = LazyLock::new(Mutex::default);
/// Counts every stop of Flow's voice.
static STOPS: AtomicU64 = AtomicU64::new(0);

fn streams() -> MutexGuard<'static, HashMap<String, Stream>> {
    STREAMS.lock().unwrap_or_else(|p| p.into_inner())
}

/// A task begins: its sentences may be spoken as they are written. The voice gets ready meanwhile.
pub fn open(app: &AppHandle, plan_id: &str) {
    super::warm_up(app);
    track(plan_id);
}

fn track(plan_id: &str) {
    let mut all = streams();
    all.retain(|_, s| s.began.elapsed() < KEEP);
    all.insert(plan_id.to_string(), Stream { began: Instant::now(), queue: VecDeque::new(), running: false, spoken: String::new(), stops: STOPS.load(Ordering::SeqCst) });
}

/// Flow stopped talking: every stream ends where it is.
pub(super) fn stopped() {
    STOPS.fetch_add(1, Ordering::SeqCst);
    for s in streams().values_mut() {
        s.queue.clear();
    }
}

/// A whole sentence of the reply being written, to be said after the ones before it.
pub fn sentence(app: &AppHandle, plan_id: &str, text: &str) {
    if text.trim().is_empty() || !super::replies_on(app) {
        return;
    }
    let start = {
        let mut all = streams();
        let Some(s) = all.get_mut(plan_id) else { return };
        if s.stops != STOPS.load(Ordering::SeqCst) {
            return;
        }
        s.queue.push_back(text.trim().to_string());
        !std::mem::replace(&mut s.running, true)
    };
    if start {
        let (app, plan_id) = (app.clone(), plan_id.to_string());
        tauri::async_runtime::spawn(async move { say_queued(&app, &plan_id).await });
    }
}

/// The run's closing reply for `plan_id`. True when the stream takes care of it: already said, or
/// queued after what the stream is saying. False when it should be said the usual way.
pub(super) fn closing(app: &AppHandle, plan_id: &str, reply: &str) -> bool {
    let start = {
        let mut all = streams();
        let Some(s) = all.get_mut(plan_id) else { return false };
        if s.stops != STOPS.load(Ordering::SeqCst) {
            return false;
        }
        if covered(&s.spoken, reply) {
            log::info!("voice: the reply was already said as it was written");
            return true;
        }
        if s.spoken.is_empty() && !s.running {
            return false;
        }
        s.queue.push_back(reply.to_string());
        !std::mem::replace(&mut s.running, true)
    };
    if start {
        let (app, plan_id) = (app.clone(), plan_id.to_string());
        tauri::async_runtime::spawn(async move { say_queued(&app, &plan_id).await });
    }
    true
}

/// Whether the closing reply's first sentence was already said by the stream.
pub fn covered(spoken: &str, reply: &str) -> bool {
    let words =
        |t: &str| flowship_core::spoken::for_speech(t).to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let first = flowship_core::spoken::Sentences::new(usize::MAX).whole(reply).into_iter().next().unwrap_or_default();
    let (spoken, first) = (words(spoken), words(&first));
    !first.is_empty() && spoken.contains(&first)
}

/// Says what is queued for `plan_id`, one utterance at a time, until the queue is empty or Flow is stopped.
async fn say_queued(app: &AppHandle, plan_id: &str) {
    loop {
        let (text, first) = {
            let mut all = streams();
            let Some(s) = all.get_mut(plan_id) else { return };
            if s.stops != STOPS.load(Ordering::SeqCst) || s.queue.is_empty() {
                s.queue.clear();
                s.running = false;
                return;
            }
            let text = s.queue.drain(..).collect::<Vec<_>>().join(" ");
            let first = s.spoken.is_empty().then(|| s.began.elapsed());
            if !s.spoken.is_empty() {
                s.spoken.push(' ');
            }
            s.spoken.push_str(&text);
            (text, first)
        };
        if let Some(after) = first {
            log::info!("agent: first words spoken {} ms after the request", after.as_millis());
        }
        let ask = super::Ask { id: plan_id.to_string(), raw: &text, voice: None, tuning: None, tone: None, follow: true, ended: None };
        match super::say(app, ask).await {
            Ok(Some((token, follows))) => {
                // On its way: the next can be made now, unless enough waits already or the voice cannot queue.
                let began = Instant::now();
                while super::is_speaking(app, &token) && (!follows || super::waiting(app) >= AHEAD) && began.elapsed() < LONGEST {
                    tokio::time::sleep(POLL).await;
                }
            }
            Ok(None) => {}
            Err(e) => log::info!("voice: a sentence was not spoken: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_already_said_as_it_was_written_is_not_said_again() {
        let spoken = "The capital of France is **Paris**. It has about two million people.";
        assert!(covered(spoken, "The capital of France is Paris. It has about two million people."));
        assert!(covered(spoken, "The capital of France is Paris."));
        assert!(!covered(spoken, "I opened Safari and searched for flights."));
        assert!(!covered("", "Done."));
        assert!(!covered(spoken, ""));
    }

    #[test]
    fn a_stop_ends_every_stream() {
        track("p-stop");
        let before = streams().get("p-stop").map(|s| s.stops).unwrap();
        streams().get_mut("p-stop").unwrap().queue.push_back("One.".into());
        stopped();
        let all = streams();
        let s = all.get("p-stop").unwrap();
        assert!(s.queue.is_empty() && s.stops == before && STOPS.load(Ordering::SeqCst) > before, "the stream is over and takes nothing more");
    }
}
