//! Obvious mode in the app (docs/obvious-mode.md). `flowship_core::obvious`
//! reads the words; this module asks whether each recipe can run on this
//! computer right now, stores an obvious part as an ordinary plan, and runs
//! the parts of a longer request in the order they were said: an obvious
//! part at once from its recipe, the rest through the full agent.
//!
//! An obvious part is a plan like any other. It runs through the runtime, so
//! the permission mode, Watch and Ghost, the approval queue and the limits
//! of a heard request (L13) apply to it as to every step. Nothing here
//! brings a FlowShip window forward, except for a part of the person's own
//! request that Flow cannot do at all, which is shown where they can act on
//! it, as the wake word always did.

use super::types::{AgentPlan, Mode, StepStatus};
use super::{Origin, music, tools, write};
use flowship_core::agent::validate;
use flowship_core::known::Known;
use flowship_core::obvious::{Control, Lookup, Part, Quick};
use serde_json::json;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// How long the list of installed apps is kept before it is read again.
const APPS_FRESH: Duration = Duration::from_secs(300);
/// How often a part that waits for the person's OK is looked at again.
const SETTLE_TICK: Duration = Duration::from_millis(250);
/// How long the short line stays on the bubble.
const LINE_HOLD: Duration = Duration::from_millis(2600);
/// The same for an answer or a copied text, which is there to be read.
const READ_HOLD: Duration = Duration::from_secs(7);
/// How long a request to write something waits for the model to load before the full agent takes it.
const MODEL_WAIT: Duration = Duration::from_millis(1500);

static APPS: Mutex<Option<(Instant, Arc<Vec<String>>)>> = Mutex::new(None);

/// The names of the apps installed here, read from the app folders (names
/// only, as `knowledge::scan` reads them) and kept for a few minutes.
fn installed_apps() -> Arc<Vec<String>> {
    let mut kept = APPS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((at, apps)) = kept.as_ref()
        && at.elapsed() < APPS_FRESH
    {
        return apps.clone();
    }
    let home = super::files::home_dir().unwrap_or_default();
    let apps: Arc<Vec<String>> = Arc::new(crate::knowledge::scan::apps(&crate::knowledge::scan::app_roots(&home)).into_iter().map(|a| a.name).collect());
    *kept = Some((Instant::now(), apps.clone()));
    apps
}

/// What this computer is like right now, as far as the recipes care.
#[derive(Clone, Copy, Debug)]
pub struct Here {
    pub windows: bool,
    /// The Music app is installed.
    pub music_installed: bool,
    /// The Music app is open.
    pub music_open: bool,
}

/// Whether a recipe can run here now. When it cannot, the request is not
/// obvious on this computer and the full agent takes it, as before.
fn ready(quick: &Quick, here: Here) -> bool {
    validate(&[quick.step()], here.windows).is_ok()
        && match quick {
            Quick::Play { .. } | Quick::Control(Control::Resume) => here.music_installed,
            // Pausing or skipping means something is playing. With Music closed it is another player's, which the full agent can look for.
            Quick::Control(_) => here.music_open,
            _ => true,
        }
}

/// The parts of a request, when Obvious mode is on, something in it is
/// obvious, and every obvious part can run here. None: the whole request
/// goes to the full agent.
pub fn parts_here(on: bool, request: &str, apps: &[String], known: &[Known], here: impl FnOnce() -> Here) -> Option<Vec<Part>> {
    if !on {
        return None;
    }
    let parts = flowship_core::obvious::split(request, &Lookup { apps, known })?;
    let here = here();
    parts.iter().all(|part| !matches!(part, Part::Obvious { quick, .. } if !ready(quick, here))).then_some(parts)
}

/// `parts_here` for the running app: the setting, the installed apps, what
/// Flow knows, and the Music app as it is now. Nothing leaves the computer.
fn parts(app: &AppHandle, request: &str) -> Option<Vec<Part>> {
    let state = app.try_state::<crate::state::AppState>()?;
    let on = state.settings.get().obvious_mode;
    if !on {
        return None;
    }
    let known = state.knowledge.known();
    let apps = installed_apps();
    parts_here(on, request, &apps, &known, || {
        let windows = cfg!(target_os = "windows");
        let music_installed = !windows && apps.iter().any(|a| a == "Music");
        Here { windows, music_installed, music_open: music_installed && music::music_running(&tools::SystemHost) }
    })
}

/// `parts`, off the async workers: it reads the app folders (every few
/// minutes) and asks the system whether Music is open.
pub async fn read_parts(app: &AppHandle, request: &str) -> Option<Vec<Part>> {
    let (app, request) = (app.clone(), request.to_string());
    let parts = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || parts(&app, &request).filter(|parts| doable(parts))).await.ok().flatten()?
    };
    // Writing needs the on-device model now. Without it the whole request goes to the full agent: nothing is half done.
    let asks_model = parts.iter().any(|part| matches!(part, Part::Obvious { quick: Quick::Write(_), .. }));
    if asks_model {
        let models = app.try_state::<crate::state::AppState>()?.paths.models();
        if let Err(why) = crate::llm::ready_within(&models, MODEL_WAIT).await {
            log::info!("agent: an obvious request to write goes to the full agent ({why})");
            return None;
        }
    }
    Some(parts)
}

/// Whether what the parts need is there at this moment: the selection or the
/// message field some writing works on, and a word this computer knows how
/// to spell. Looks at the field only when a part needs it.
fn doable(parts: &[Part]) -> bool {
    let quicks = || parts.iter().filter_map(|part| if let Part::Obvious { quick, .. } = part { Some(quick) } else { None });
    let spelled = quicks().all(|quick| match quick {
        Quick::Answer(asked) => spells(asked, crate::knowledge::lexicon().as_deref()),
        _ => true,
    });
    let writes: Vec<&flowship_core::obvious::write::Writing> = quicks().filter_map(|quick| if let Quick::Write(writing) = quick { Some(writing) } else { None }).collect();
    if !spelled || !writes.iter().any(|w| w.selection || w.message) {
        return spelled;
    }
    let field = crate::platform::capture_context(0);
    writes.iter().all(|writing| write::fits(writing, &field))
}

/// A word to spell has to be one the dictionary has: what the recognizer
/// heard may not be a word, and then its letters would be wrong.
fn spells(asked: &str, words: Option<&flowship_core::known::Lexicon>) -> bool {
    match flowship_core::obvious::compute::read(asked) {
        Some(flowship_core::obvious::compute::Question::Spelled(word)) => words.is_some_and(|words| words.is_word(&word)),
        _ => true,
    }
}

/// The recipes of a request in which every part is obvious, in order.
pub async fn whole(app: &AppHandle, request: &str) -> Option<Vec<Quick>> {
    read_parts(app, request)
        .await?
        .into_iter()
        .map(|part| match part {
            Part::Obvious { quick, .. } => Some(quick),
            Part::Rest { .. } => None,
        })
        .collect()
}

/// One stretch of a request: obvious parts said in a row, which run as one
/// plan, or what goes to the full agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leg {
    Quick { text: String, quicks: Vec<Quick> },
    Rest { text: String },
}

/// The parts as legs, in the order they were said.
pub fn legs(parts: Vec<Part>) -> Vec<Leg> {
    let mut out: Vec<Leg> = Vec::new();
    for part in parts {
        match (part, out.last_mut()) {
            (Part::Obvious { text, quick }, Some(Leg::Quick { text: said, quicks })) => {
                said.push_str(", then ");
                said.push_str(&text);
                quicks.push(quick);
            }
            (Part::Obvious { text, quick }, _) => out.push(Leg::Quick { text, quicks: vec![quick] }),
            (Part::Rest { text }, _) => out.push(Leg::Rest { text }),
        }
    }
    out
}

/// The short line for the bubble: "Playing Christmas music in Apple Music".
pub fn line(quicks: &[Quick]) -> String {
    quicks.iter().map(Quick::line).collect::<Vec<_>>().join(". ")
}

/// What the bubble shows for obvious parts that ran: the short line, or,
/// when the one recipe did something a little different from what its line
/// promises (a song's station began with another song), what it said it did.
pub fn done_line(quicks: &[Quick], said: &str) -> String {
    let short = line(quicks);
    let said = said.trim().trim_end_matches('.');
    // An answer is what was asked for, also next to other parts (`leg_end` puts them together).
    if quicks.len() > 1 && quicks.iter().any(to_read) && !said.is_empty() {
        return said.to_string();
    }
    if quicks.len() == 1 && !said.is_empty() && !said.starts_with(&short) { said.to_string() } else { short }
}

/// Its result is there to be read, not only to say that it is done.
fn to_read(quick: &Quick) -> bool {
    matches!(quick, Quick::Answer(_) | Quick::Write(_) | Quick::Reminder { .. })
}

/// How one leg ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegEnd {
    /// Every step ran. With it, what the last step said it did.
    Done(String),
    /// A step failed, or no plan came back. The reason is the plain line the person reads.
    Failed(String),
    /// The person said no to a step, or a step is never allowed.
    Declined,
    /// A step still waits for the person's OK in the approval queue.
    Waiting,
    /// Flow cannot do it (no steps, or a key is missing); the plan says why.
    Cannot,
    /// Stop or Esc: nothing after it runs.
    Stopped,
}

impl LegEnd {
    fn word(&self) -> &'static str {
        match self {
            LegEnd::Done(_) => "done",
            LegEnd::Failed(_) => "failed",
            LegEnd::Declined => "declined",
            LegEnd::Waiting => "waiting",
            LegEnd::Cannot => "cannot",
            LegEnd::Stopped => "stopped",
        }
    }
}

/// How a plan that has run stands.
pub fn leg_end(plan: &AgentPlan, stopped: bool) -> LegEnd {
    let has = |status: StepStatus| plan.steps.iter().find(|s| s.status == status);
    if stopped {
        LegEnd::Stopped
    } else if let Some(failed) = has(StepStatus::Failed) {
        LegEnd::Failed(failed.result.clone().unwrap_or_default())
    } else if has(StepStatus::WaitingApproval).is_some() || has(StepStatus::Running).is_some() || has(StepStatus::Pending).is_some() {
        LegEnd::Waiting
    } else if has(StepStatus::Skipped).is_some() {
        LegEnd::Declined
    } else {
        // Every result when one of them is to be read, else the last one.
        let read = plan.steps.iter().any(|step| matches!(step.tool.as_str(), "answer.compute" | "text.write" | "reminder.add"));
        let results: Vec<String> = plan.steps.iter().filter_map(|step| step.result.clone()).collect();
        LegEnd::Done(if read { results.join(" ") } else { results.last().cloned().unwrap_or_default() })
    }
}

/// A plan the full agent made for the rest of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub id: String,
    /// No steps: Flow cannot do it, or a key is missing.
    pub empty: bool,
}

/// What running the legs needs from the app. The app's is `PersonRelay`; tests use a fake.
pub trait RelayHost: Send + Sync {
    /// Stores the plan of obvious parts. At once, and on this computer only.
    fn quick(&self, text: &str, quicks: &[Quick]) -> Result<String, String>;
    /// Plans the rest with the full agent, as a request of its own.
    fn plan(&self, rest: &str) -> impl Future<Output = Result<Planned, String>> + Send;
    /// Runs a plan. With `more` to come after it, a step that waits for the
    /// person's OK is waited for too, so the order that was said holds.
    fn run(&self, plan_id: &str, more: bool) -> impl Future<Output = LegEnd> + Send;
    /// Obvious parts ended: the short line, or the reason they did not run.
    fn quick_ended(&self, quicks: &[Quick], end: &LegEnd);
    /// The full agent cannot do the rest: said where the person can act on it.
    fn cannot(&self, plan: &Planned);
    /// No plan came back for the rest.
    fn no_plan(&self, why: &str);
}

/// Runs a request's legs in the order they were said. An obvious leg runs at
/// once from its recipe, and while it runs the rest that follows is planned,
/// so nothing waits on a model that does not have to. Each leg is handed
/// over once: the agent gets the rest's own words and never the obvious
/// part's. Stop and Esc end the whole request.
pub async fn relay<H: RelayHost>(host: &H, legs: &[Leg]) -> Vec<LegEnd> {
    let mut ends = Vec::new();
    let mut planned: Option<Result<Planned, String>> = None;
    for (i, leg) in legs.iter().enumerate() {
        let more = i + 1 < legs.len();
        let end = match leg {
            Leg::Quick { text, quicks } => {
                let end = match (host.quick(text, quicks), legs.get(i + 1)) {
                    (Err(why), _) => LegEnd::Failed(why),
                    (Ok(id), Some(Leg::Rest { text: rest })) => {
                        let (end, plan) = tokio::join!(host.run(&id, more), host.plan(rest));
                        planned = Some(plan);
                        end
                    }
                    (Ok(id), _) => host.run(&id, more).await,
                };
                host.quick_ended(quicks, &end);
                end
            }
            Leg::Rest { text } => {
                let plan = match planned.take() {
                    Some(plan) => plan,
                    None => host.plan(text).await,
                };
                match plan {
                    Err(why) => {
                        host.no_plan(&why);
                        LegEnd::Failed(why)
                    }
                    Ok(plan) if plan.empty => {
                        host.cannot(&plan);
                        LegEnd::Cannot
                    }
                    Ok(plan) => host.run(&plan.id, more).await,
                }
            }
        };
        let stopped = end == LegEnd::Stopped;
        ends.push(end);
        if stopped {
            break;
        }
    }
    ends
}

/// What the log says about how the legs ended: kinds only, never the words.
pub fn ends_line(ends: &[LegEnd]) -> String {
    ends.iter().map(LegEnd::word).collect::<Vec<_>>().join(", ")
}

/* ---------------------------------------------------------------- the app */

/// Runs one stored plan as a leg, in the mode the request said, if it said one.
pub async fn run_leg(app: &AppHandle, plan_id: &str, mode: Option<Mode>, more: bool) -> LegEnd {
    let Some(agent) = app.try_state::<super::AgentState>() else { return LegEnd::Failed("Flow is not ready yet.".into()) };
    super::mark_wake(plan_id);
    if let Some(plan) = agent.runtime.peek(plan_id) {
        let _ = app.emit("agent-wake", json!({ "plan": plan, "running": true }));
    }
    let mut plan = match super::run_plan(app, plan_id, mode).await {
        Ok(plan) => plan,
        Err(why) => return LegEnd::Failed(why),
    };
    // A step waits in the approval queue. What comes after it was said after it, so it waits for the answer
    // (no answer in time is a no, which the queue gives by itself).
    let since = Instant::now();
    while more && leg_end(&plan, agent.runtime.was_stopped(plan_id)) == LegEnd::Waiting && since.elapsed() < crate::approvals::TASK_WAIT + Duration::from_secs(30) {
        tokio::time::sleep(SETTLE_TICK).await;
        if let Some(now) = agent.runtime.peek(plan_id) {
            plan = now;
        }
    }
    leg_end(&plan, agent.runtime.was_stopped(plan_id))
}

/// Shows how obvious parts ended on the bubble: the short line when they
/// ran, the plain reason when one failed. A part that waits for an OK, was
/// declined or was stopped has its own card or line already.
pub fn show_quick_end(app: &AppHandle, quicks: &[Quick], end: &LegEnd) {
    let Some(state) = app.try_state::<crate::state::AppState>() else { return };
    match end {
        LegEnd::Done(said) => {
            let copied = said.strip_prefix(write::COPIED).filter(|_| matches!(quicks, [Quick::Write(_)]));
            match copied {
                // The bubble says "Copied" itself and shows the text.
                Some(text) => state.bubble.finish(crate::bubble::BubbleState::Copied, Some(text.to_string()), READ_HOLD),
                None => {
                    let hold = if quicks.iter().any(to_read) { READ_HOLD } else { LINE_HOLD };
                    state.bubble.finish(crate::bubble::BubbleState::Inserted, Some(done_line(quicks, said)), hold);
                }
            }
        }
        LegEnd::Failed(why) if !why.trim().is_empty() => state.bubble.error(why.clone()),
        _ => {}
    }
}

/// The person's own request, run leg by leg.
pub struct PersonRelay {
    pub app: AppHandle,
    /// Watch or Ghost, when the request said which.
    pub mode: Option<Mode>,
    /// What was dictated before the wake word, for the full agent's part.
    pub context: Option<String>,
}

impl RelayHost for PersonRelay {
    fn quick(&self, text: &str, quicks: &[Quick]) -> Result<String, String> {
        super::quick_plan(&self.app, text, quicks, Origin::Person).map(|plan| plan.id)
    }

    async fn plan(&self, rest: &str) -> Result<Planned, String> {
        let plan = super::plan_request(&self.app, rest.to_string(), self.context.clone(), Origin::Person).await?;
        Ok(Planned { empty: plan.steps.is_empty(), id: plan.id })
    }

    async fn run(&self, plan_id: &str, more: bool) -> LegEnd {
        run_leg(&self.app, plan_id, self.mode, more).await
    }

    fn quick_ended(&self, quicks: &[Quick], end: &LegEnd) {
        show_quick_end(&self.app, quicks, end);
    }

    fn cannot(&self, plan: &Planned) {
        if let Some(plan) = self.app.try_state::<super::AgentState>().and_then(|agent| agent.runtime.peek(&plan.id)) {
            super::mark_wake(&plan.id);
            let _ = self.app.emit("agent-wake", json!({ "plan": plan, "running": false }));
        }
        super::show_wake_plan(&self.app);
    }

    fn no_plan(&self, why: &str) {
        if let Some(state) = self.app.try_state::<crate::state::AppState>() {
            state.bubble.error(why.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::plan::obvious_plan;
    use super::super::runtime::tests::{harness, said};
    use super::super::runtime::{Policy, RunPrefs};
    use super::super::tools::Vars;
    use super::*;
    use flowship_core::known::KnownKind;
    use flowship_core::obvious::{MusicKind, Volume};
    use flowship_core::permissions::{CustomRules, PermissionMode};

    fn apps() -> Vec<String> {
        ["Safari", "Notes", "Music"].iter().map(|a| a.to_string()).collect()
    }

    const MAC: Here = Here { windows: false, music_installed: true, music_open: true };

    fn christmas() -> Quick {
        Quick::Play { query: "Christmas".into(), kind: MusicKind::Genre, artist: None, label: "Christmas music".into() }
    }

    fn cut(request: &str, here: Here) -> Option<Vec<Leg>> {
        parts_here(true, request, &apps(), &[], || here).map(legs)
    }

    #[test]
    fn obvious_is_off_when_the_switch_is_off() {
        assert!(parts_here(true, "play some Christmas music", &apps(), &[], || MAC).is_some());
        // Off: nothing is read, and the computer is not even looked at.
        assert_eq!(parts_here(false, "play some Christmas music", &apps(), &[], || panic!("not asked")), None);
        // Nothing obvious in it: the computer is not looked at either.
        assert_eq!(parts_here(true, "write my essay", &apps(), &[], || panic!("not asked")), None);
    }

    #[test]
    fn obvious_only_what_can_run_here_is_obvious() {
        // Windows has no music or volume recipe: the full agent takes it, as before.
        let windows = Here { windows: true, music_installed: false, music_open: false };
        assert_eq!(cut("play some Christmas music", windows), None);
        assert_eq!(cut("set the volume to 40", windows), None);
        assert!(cut("open Safari", windows).is_some());
        // Music is closed: pause and skip are another player's business. Playing opens Music.
        let closed = Here { music_open: false, ..MAC };
        assert_eq!(cut("pause the music", closed), None);
        assert_eq!(cut("skip this song", closed), None);
        assert!(cut("play some Christmas music", closed).is_some());
        assert!(cut("pause the music", MAC).is_some());
        // One part that cannot run here takes the whole request to the agent: nothing is half done.
        assert_eq!(cut("pause the music and then write my essay", closed), None);
        // No Music app at all.
        let none = Here { music_installed: false, music_open: false, ..MAC };
        assert_eq!(cut("play some Christmas music", none), None);
        assert!(cut("set the volume to 40", none).is_some());
        // A known site opens by name.
        let known = [Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com")];
        assert!(parts_here(true, "open DeltaMath", &apps(), &known, || MAC).is_some());
    }

    #[test]
    fn obvious_parts_in_a_row_are_one_leg() {
        // Something opened with more to do after it may be where that is meant to happen: left whole.
        assert_eq!(cut("open Notes and then write my essay", MAC), None);
        assert_eq!(cut("open Music and play some Christmas music", MAC), None);
        let got = cut("play some Christmas music and turn it up, then write my essay. After that set the volume to 30", MAC).unwrap();
        assert_eq!(
            got,
            vec![
                Leg::Quick { text: "play some Christmas music, then turn it up".into(), quicks: vec![christmas(), Quick::Volume(Volume::Up)] },
                Leg::Rest { text: "write my essay".into() },
                Leg::Quick { text: "set the volume to 30".into(), quicks: vec![Quick::Volume(Volume::Set(30))] },
            ]
        );
        assert_eq!(line(&[christmas(), Quick::Volume(Volume::Up)]), "Playing Christmas music in Apple Music. Turned the volume up");
        // The bubble: the short line, unless the one recipe said it did something else.
        assert_eq!(done_line(&[christmas()], "Playing Christmas music in Apple Music, starting with Last Christmas by Wham!."), "Playing Christmas music in Apple Music");
        assert_eq!(done_line(&[christmas()], ""), "Playing Christmas music in Apple Music");
        let other = "Apple Music started the station of Hello by Adele with All of Me by John Legend first. It does not start with a song it played a short while ago.";
        assert_eq!(done_line(&[christmas()], other), other.trim_end_matches('.'));
    }

    /// Records what the relay asked for, in order.
    #[derive(Default)]
    struct Fake {
        events: Mutex<Vec<String>>,
        /// How the plan with this id ends; Done otherwise.
        ends: Vec<(&'static str, LegEnd)>,
        /// The rest cannot be planned, or the plan has no steps.
        no_plan: bool,
        empty_plan: bool,
        /// Planning the rest takes this long.
        plan_takes: Duration,
    }

    impl Fake {
        fn note(&self, what: String) {
            self.events.lock().unwrap().push(what);
        }

        fn events(&self) -> Vec<String> {
            self.events.lock().unwrap().clone()
        }
    }

    impl RelayHost for Fake {
        fn quick(&self, text: &str, quicks: &[Quick]) -> Result<String, String> {
            let n = self.events().iter().filter(|e| e.starts_with("quick ")).count() + 1;
            self.note(format!("quick {text} [{}]", quicks.iter().map(|q| q.step().tool).collect::<Vec<_>>().join(", ")));
            Ok(format!("q{n}"))
        }

        async fn plan(&self, rest: &str) -> Result<Planned, String> {
            self.note(format!("plan {rest}"));
            tokio::time::sleep(self.plan_takes).await;
            self.note("planned".into());
            if self.no_plan {
                return Err("Flow could not make a plan for that.".into());
            }
            let n = self.events().iter().filter(|e| e.starts_with("plan ")).count();
            Ok(Planned { id: format!("p{n}"), empty: self.empty_plan })
        }

        async fn run(&self, plan_id: &str, more: bool) -> LegEnd {
            self.note(format!("run {plan_id}{}", if more { " (more follows)" } else { "" }));
            tokio::time::sleep(Duration::from_millis(5)).await;
            self.note(format!("ran {plan_id}"));
            self.ends.iter().find(|(id, _)| *id == plan_id).map(|(_, end)| end.clone()).unwrap_or(done())
        }

        fn quick_ended(&self, quicks: &[Quick], end: &LegEnd) {
            self.note(match end {
                LegEnd::Done(said) => format!("bubble {}", done_line(quicks, said)),
                LegEnd::Failed(why) => format!("bubble error {why}"),
                other => format!("no bubble ({})", other.word()),
            });
        }

        fn cannot(&self, plan: &Planned) {
            self.note(format!("cannot {}", plan.id));
        }

        fn no_plan(&self, why: &str) {
            self.note(format!("no plan {why}"));
        }
    }

    fn done() -> LegEnd {
        LegEnd::Done(String::new())
    }

    fn relay_now(host: &Fake, request: &str) -> Vec<LegEnd> {
        let legs = cut(request, MAC).unwrap_or_else(|| panic!("nothing obvious in {request}"));
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async { tokio::time::timeout(Duration::from_secs(10), relay(host, &legs)).await.expect("the relay ended") })
    }

    /// The brief's request: the music plays at once from its recipe, the
    /// rest goes to the full agent in its own words, in the order said.
    #[test]
    fn obvious_compound_request_runs_the_quick_part_then_hands_over_the_rest() {
        let host = Fake::default();
        let ends = relay_now(&host, "Play some Christmas music, and then write a short poem about snow in my Notes document.");
        assert_eq!(ends, vec![done(), done()]);
        assert_eq!(
            host.events(),
            vec![
                "quick Play some Christmas music [music.play]",
                // The music starts and the rest is planned at the same moment: the quick part waits on no model.
                "run q1 (more follows)",
                "plan write a short poem about snow in my Notes document",
                "planned",
                "ran q1",
                "bubble Playing Christmas music in Apple Music",
                // Only now, after the music, the agent's part runs.
                "run p1",
                "ran p1",
            ]
        );
        // Nothing lost, nothing twice: the agent never sees the music, and the music is asked for once.
        let events = host.events();
        assert_eq!(events.iter().filter(|e| e.starts_with("plan ")).count(), 1);
        assert_eq!(events.iter().filter(|e| e.starts_with("quick ")).count(), 1);
        assert!(events.iter().filter(|e| e.starts_with("plan ")).all(|e| !e.to_lowercase().contains("christmas")));
    }

    /// A slow planner does not hold the music back, and the agent's part still waits for its turn.
    #[test]
    fn obvious_compound_request_does_not_wait_for_the_planner() {
        let host = Fake { plan_takes: Duration::from_millis(60), ..Fake::default() };
        relay_now(&host, "play some Christmas music and then summarize my unread email");
        let events = host.events();
        let at = |what: &str| events.iter().position(|e| e == what).unwrap_or_else(|| panic!("{what} in {events:?}"));
        assert!(at("ran q1") < at("planned"), "the music was done before the plan came back: {events:?}");
        assert!(at("planned") < at("run p1"));
    }

    #[test]
    fn obvious_compound_request_keeps_the_spoken_order_when_the_rest_comes_first() {
        let host = Fake::default();
        let ends = relay_now(&host, "Summarize my unread email and then play some Christmas music, then draft a reply to Sam");
        assert_eq!(ends, vec![done(), done(), done()]);
        assert_eq!(
            host.events(),
            vec![
                "plan Summarize my unread email",
                "planned",
                "run p1 (more follows)",
                "ran p1",
                "quick play some Christmas music [music.play]",
                "run q1 (more follows)",
                "plan draft a reply to Sam",
                "planned",
                "ran q1",
                "bubble Playing Christmas music in Apple Music",
                "run p2",
                "ran p2",
            ]
        );
    }

    /// A recipe that fails says so and the rest still gets its turn; Stop ends everything.
    #[test]
    fn obvious_compound_request_says_a_failure_and_stops_on_stop() {
        let why = "Apple Music has nothing for \u{201c}Christmas\u{201d}.";
        let failed = Fake { ends: vec![("q1", LegEnd::Failed(why.into()))], ..Fake::default() };
        assert_eq!(relay_now(&failed, "play some Christmas music and then write my essay"), vec![LegEnd::Failed(why.into()), done()]);
        assert!(failed.events().contains(&format!("bubble error {why}")), "{:?}", failed.events());
        assert!(failed.events().contains(&"run p1".to_string()), "the essay still gets its turn");

        let stopped = Fake { ends: vec![("q1", LegEnd::Stopped)], ..Fake::default() };
        assert_eq!(relay_now(&stopped, "play some Christmas music and then write my essay"), vec![LegEnd::Stopped]);
        assert!(stopped.events().iter().all(|e| !e.starts_with("run p")), "nothing runs after Stop: {:?}", stopped.events());

        // The person said no to the music: no line claims it played, and the essay goes on.
        let declined = Fake { ends: vec![("q1", LegEnd::Declined)], ..Fake::default() };
        assert_eq!(relay_now(&declined, "play some Christmas music and then write my essay"), vec![LegEnd::Declined, done()]);
        assert!(declined.events().contains(&"no bubble (declined)".to_string()));

        // The agent cannot do the rest: said where the person can act; the music played all the same.
        let cannot = Fake { empty_plan: true, ..Fake::default() };
        assert_eq!(relay_now(&cannot, "play some Christmas music and then write my essay"), vec![done(), LegEnd::Cannot]);
        assert!(cannot.events().contains(&"cannot p1".to_string()));
        let no_plan = Fake { no_plan: true, ..Fake::default() };
        assert_eq!(relay_now(&no_plan, "play some Christmas music and then write my essay").len(), 2);
        assert!(no_plan.events().contains(&"no plan Flow could not make a plan for that.".to_string()));
        assert_eq!(ends_line(&[done(), LegEnd::Failed("words that were heard".into())]), "done, failed");
    }

    fn prefs(permission: PermissionMode) -> RunPrefs {
        RunPrefs { mode: Mode::Ghost, policy: Policy { mode: permission, rules: CustomRules::default() } }
    }

    fn block<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap().block_on(f)
    }

    /// An obvious plan is an ordinary plan: Auto runs it, Manual asks first
    /// in the approval queue's way, and a heard one never runs above Auto.
    #[test]
    fn obvious_plan_follows_the_permission_mode_like_any_plan() {
        let quicks = [Quick::OpenApp { name: "Notes".into() }, Quick::Volume(Volume::Mute)];
        let build = || obvious_plan("open Notes and mute the sound", &quicks, false, crate::db::new_id(), crate::db::now_iso()).expect("a plan");
        let built = build();
        assert_eq!(built.plan.steps.len(), 2);
        assert_eq!(built.plan.model, format!("{} Obvious mode", crate::brand::app_name()));
        assert_eq!(built.plan.summary, "Open Notes, then Mute the sound.");

        // Auto: both run, in order, in the background as Ghost does, and the result is the reply.
        let h = harness();
        let plan = h.rt.insert_from(build(), Vars::new(), &prefs(PermissionMode::Auto).policy, Origin::Person);
        assert_eq!(plan.reply, None, "nothing is said before it is done");
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Auto))).unwrap();
        assert_eq!(leg_end(&ran, false), LegEnd::Done("Muted the sound.".into()));
        assert_eq!(h.host.opened(), vec!["app Notes [background]".to_string()]);
        assert_eq!(h.host.ran.lock().unwrap().clone(), vec!["osascript -e set volume with output muted".to_string()]);
        assert_eq!(ran.reply.as_deref(), Some("Muted the sound."));
        assert_eq!(said(&h), vec!["Muted the sound.".to_string()], "said once, when it is done");

        // Music that was just paused or started is not talked over: the line is on screen only.
        let h = harness();
        let pause = obvious_plan("pause the music", &[Quick::Control(Control::Pause)], false, crate::db::new_id(), crate::db::now_iso()).unwrap();
        let plan = h.rt.insert_from(pause, Vars::new(), &prefs(PermissionMode::Auto).policy, Origin::Person);
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Auto))).unwrap();
        assert_eq!(leg_end(&ran, false), LegEnd::Done("Paused the music.".into()));
        assert_eq!(ran.reply.as_deref(), Some("Paused the music."));
        assert!(said(&h).is_empty(), "{:?}", said(&h));

        // Manual: the first step waits for the person, and nothing has run.
        let h = harness();
        let plan = h.rt.insert_from(build(), Vars::new(), &prefs(PermissionMode::Manual).policy, Origin::Person);
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Manual))).unwrap();
        assert_eq!(ran.steps[0].status, StepStatus::WaitingApproval);
        assert_eq!(leg_end(&ran, false), LegEnd::Waiting);
        assert!(h.host.opened().is_empty() && h.host.ran.lock().unwrap().is_empty(), "nothing ran before the OK");
        assert_eq!(h.rt.peek(&plan.id).map(|p| p.steps[0].status), Some(StepStatus::WaitingApproval));
        // Declined: skipped, and the leg says so.
        block(h.rt.deny(&plan.id, "s1", Mode::Ghost)).unwrap();
        assert_eq!(h.rt.peek(&plan.id).unwrap().steps[0].status, StepStatus::Skipped);

        // Heard, with Rogue saved: capped at Auto, where these steps run; with Manual saved it still asks.
        let h = harness();
        let plan = h.rt.insert_from(build(), Vars::new(), &prefs(PermissionMode::Rogue).policy, Origin::Heard);
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Rogue))).unwrap();
        assert_eq!(leg_end(&ran, false), LegEnd::Done("Muted the sound.".into()));
        assert!(ran.steps.iter().all(|s| s.reason.as_deref() != Some("Rogue mode runs every step without pausing.")), "a heard plan never runs in Rogue");
        let h = harness();
        let plan = h.rt.insert_from(build(), Vars::new(), &prefs(PermissionMode::Manual).policy, Origin::Heard);
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Manual))).unwrap();
        assert_eq!(leg_end(&ran, false), LegEnd::Waiting);
        assert!(h.host.opened().is_empty());

        // Stop: what has not run is skipped, and the leg ends as stopped.
        let h = harness();
        let plan = h.rt.insert_from(build(), Vars::new(), &prefs(PermissionMode::Manual).policy, Origin::Person);
        h.rt.stop(&plan.id, Mode::Ghost).unwrap();
        assert!(h.rt.was_stopped(&plan.id));
        assert_eq!(leg_end(&h.rt.peek(&plan.id).unwrap(), h.rt.was_stopped(&plan.id)), LegEnd::Stopped);
        // A recipe this system does not have gives no plan.
        assert!(obvious_plan("mute the sound", &[Quick::Volume(Volume::Mute)], true, crate::db::new_id(), crate::db::now_iso()).is_none());
    }

    /// This Mac as the recipes see it: `cargo test -p flowship --offline live_obvious -- --ignored --nocapture --test-threads=1`.
    #[test]
    #[ignore = "reads the installed apps and whether Music is open on this Mac"]
    fn live_obvious_reads_this_mac() {
        let apps = installed_apps();
        assert!(apps.iter().any(|a| a == "Music") && apps.iter().any(|a| a == "Safari"), "{} apps, without Music or Safari", apps.len());
        let open = music::music_running(&tools::SystemHost);
        let here = Here { windows: false, music_installed: true, music_open: open };
        println!("live: {} installed apps; Music is {}", apps.len(), if open { "open" } else { "closed" });
        let cut = |request: &str| parts_here(true, request, &apps, &[], || here).map(legs);
        assert_eq!(cut("play some Christmas music").map(|l| l.len()), Some(1));
        assert_eq!(cut("open Safari").map(|l| l.len()), Some(1));
        assert_eq!(cut("pause the music").is_some(), open, "pause is obvious only while Music is open");
        assert_eq!(cut("open An App That Is Not Installed"), None);
        assert_eq!(cut("play some Christmas music, and then tidy my Downloads folder").map(|l| l.len()), Some(2));
    }

    /// A recipe that fails is a failed step with its plain reason, as the person reads it.
    #[test]
    fn obvious_plan_that_fails_says_why() {
        let h = harness();
        // The fake Mac answers "ok" to everything, which is no volume level.
        let built = obvious_plan("set the volume to 40", &[Quick::Volume(Volume::Set(40))], false, crate::db::new_id(), crate::db::now_iso()).unwrap();
        let plan = h.rt.insert_from(built, Vars::new(), &prefs(PermissionMode::Auto).policy, Origin::Person);
        let ran = block(h.rt.run(&plan.id, &prefs(PermissionMode::Auto))).unwrap();
        let LegEnd::Failed(why) = leg_end(&ran, false) else { panic!("{ran:?}") };
        assert!(why.starts_with("This sound output has no volume control"), "{why}");
        assert!(ran.reply.as_deref().is_some_and(|r| r.starts_with("I could not set the volume to 40 percent.")), "{:?}", ran.reply);
    }
}
