//! The Scribe pipeline: raw recognizer text in, the text FlowShip inserts out.
//!
//! Order matters: spoken commands first (they change structure), then fillers,
//! self-corrections, lists, names from the user's Mac, dictionary, names from
//! context, people from the user's Mac, sentence finishing, snippets, style,
//! and finally fitting the text to the cursor.

use crate::edits::{backtrack, remove_fillers, spoken_commands, spoken_lists};
use crate::known::{Known, Lexicon, apply_known_people, apply_known_sounds, apply_known_terms, known_in};
use crate::prompt::{self, Agent};
use crate::smart::AppKind;
use crate::text::{DictEntry, Snippet, Tone, apply_context_names, apply_dictionary, apply_snippets, apply_tone, finish_sentences, fit_to_cursor};
use crate::token::{render, tokenize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cleanup {
    /// The recognizer's words as heard, plus dictionary and snippets.
    None,
    /// Fillers, self-corrections, lists, spoken formatting, casing, punctuation.
    #[default]
    Light,
    /// Light, then the optional on-device language model polish (applied by the caller).
    Medium,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub cleanup: Cleanup,
    pub backtrack: bool,
    pub spoken_formatting: bool,
    pub dictionary: Vec<DictEntry>,
    pub snippets: Vec<Snippet>,
    pub tone: Option<Tone>,
    /// Smart mode: app-aware behavior (Prompt Mode, code-aware output) and names from context.
    pub smart: bool,
    /// Where the text is going, from `smart::classify`.
    pub app_kind: Option<AppKind>,
    /// In an AI chat, the assistant the prompt is for (`prompt::agent_for`), which picks Prompt Mode's layout.
    pub prompt_agent: Agent,
}

impl Options {
    pub fn light() -> Self {
        Options { cleanup: Cleanup::Light, backtrack: true, spoken_formatting: true, smart: true, ..Default::default() }
    }
}

/// What FlowShip knows about where the text is going. All optional.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// Names seen near the cursor: recipients, participants, nearby proper nouns.
    pub names: Vec<String>,
    pub before_cursor: String,
    pub after_cursor: String,
    /// What Flow knows from the user's Mac (D83), empty unless the user allowed it.
    pub known: Arc<Vec<Known>>,
    /// Ordinary English words, so a known name never replaces one.
    pub lexicon: Option<Arc<Lexicon>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    /// Human-readable names of the edits applied, shown in history.
    pub edits: Vec<&'static str>,
    /// The text after each step that changed it, from what was heard to what
    /// is inserted, so the live transcript shows which step removed or changed
    /// which words. The first is "heard" (the raw text); the last is `text`.
    pub stages: Vec<Stage>,
}

/// The text after one step of the pipeline (`Output::stages`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    /// "heard", or the edit's name as in `Output::edits` ("filler words",
    /// "backtrack" for self-corrections and "scratch that", ...), or "cursor
    /// fit" for the last fitting of case and spaces to the cursor.
    pub kind: &'static str,
    pub text: String,
}

/// Adds a stage when the text changed since the last one.
fn mark(stages: &mut Vec<Stage>, kind: &'static str, text: String) {
    if stages.last().is_none_or(|s| s.text != text) {
        stages.push(Stage { kind, text });
    }
}

pub fn process(raw: &str, opts: &Options, ctx: &Context) -> Output {
    let mut edits: Vec<&'static str> = Vec::new();
    let mut stages = vec![Stage { kind: "heard", text: raw.trim().to_string() }];
    let mut toks = tokenize(raw.trim());

    if opts.cleanup != Cleanup::None {
        if opts.spoken_formatting {
            let (t, c) = spoken_commands(toks);
            toks = t;
            if c {
                edits.push("spoken formatting");
                mark(&mut stages, "spoken formatting", render(&toks));
            }
        }
        let (t, c) = remove_fillers(toks);
        toks = t;
        if c {
            edits.push("filler words");
            mark(&mut stages, "filler words", render(&toks));
        }
        if opts.backtrack {
            let (t, c) = backtrack(toks);
            toks = t;
            if c {
                edits.push("backtrack");
                mark(&mut stages, "backtrack", render(&toks));
            }
        }
        let (t, c) = spoken_lists(toks);
        toks = t;
        if c {
            edits.push("spoken list");
            mark(&mut stages, "spoken list", render(&toks));
        }
    }

    // Names from the user's Mac before the dictionary, so the user's own words still win.
    let lexicon = ctx.lexicon.as_deref();
    let mut from_mac = false;
    if !ctx.known.is_empty() {
        let (t, c) = apply_known_terms(toks, &ctx.known, lexicon);
        toks = t;
        from_mac |= c;
        if c {
            mark(&mut stages, "names from your Mac", render(&toks));
        }
    }
    let (t, c) = apply_dictionary(toks, &opts.dictionary);
    toks = t;
    if c {
        edits.push("dictionary");
        mark(&mut stages, "dictionary", render(&toks));
    }
    if opts.smart {
        let (t, c) = apply_context_names(toks, &ctx.names);
        toks = t;
        if c {
            edits.push("names from context");
            mark(&mut stages, "names from context", render(&toks));
        }
    }
    if !ctx.known.is_empty() {
        let (t, c) = apply_known_people(toks, &ctx.known, lexicon);
        toks = t;
        from_mac |= c;
        if c {
            mark(&mut stages, "names from your Mac", render(&toks));
        }
        // Then the user's other names by sound ("Crillion" for Krillion); the
        // dictionary's words and the names on screen stay as they are.
        let keep: Vec<String> = opts.dictionary.iter().flat_map(|d| [Some(d.term.clone()), d.heard_as.clone()]).flatten().chain(ctx.names.iter().cloned()).collect();
        let (t, c) = apply_known_sounds(toks, &ctx.known, lexicon, &keep);
        toks = t;
        from_mac |= c;
        if c {
            mark(&mut stages, "names from your Mac", render(&toks));
        }
    }
    if from_mac {
        edits.push("names from your Mac");
    }

    if opts.cleanup != Cleanup::None {
        let before = render(&toks);
        toks = finish_sentences(toks);
        let after = render(&toks);
        if after != before {
            edits.push("punctuation");
            mark(&mut stages, "punctuation", after);
        }
    }

    let mut text = render(&toks);
    let (t, c) = apply_snippets(&text, &opts.snippets);
    text = t;
    if c {
        edits.push("snippet");
        mark(&mut stages, "snippet", text.clone());
    }

    let kind = if opts.smart { opts.app_kind } else { None };
    if opts.cleanup != Cleanup::None {
        match kind {
            Some(AppKind::AiChat) => {
                let shaped = prompt::shape(&text, opts.prompt_agent);
                if shaped != text {
                    edits.push("prompt mode");
                }
                text = shaped;
                mark(&mut stages, "prompt mode", text.clone());
            }
            // A dictated shell command should not end with a period.
            Some(AppKind::Terminal) if !text.contains('\n') && text.ends_with('.') && text.matches('.').count() == 1 => {
                text.pop();
                edits.push("code mode");
                mark(&mut stages, "code mode", text.clone());
            }
            _ => {}
        }
    }

    let styled_kind = !matches!(kind, Some(AppKind::AiChat | AppKind::Code | AppKind::Terminal));
    // Known names in the text keep their capitals through styles and cursor fitting.
    let mut keep_case: Vec<String> = ctx.names.clone();
    if !ctx.known.is_empty() {
        keep_case.extend(known_in(&text, &ctx.known));
    }
    if let (Some(tone), true, true) = (opts.tone, opts.cleanup != Cleanup::None, styled_kind) {
        let styled = apply_tone(&text, tone, &keep_case);
        if styled != text {
            edits.push("style");
        }
        text = styled;
        mark(&mut stages, "style", text.clone());
    }

    keep_case.extend(opts.dictionary.iter().map(|d| d.term.clone()));
    let fitted = fit_to_cursor(&text, &ctx.before_cursor, &ctx.after_cursor, &keep_case);
    // Steps that changed only spaces (tokenizing) fold into the last stage, so it always ends on the text inserted.
    mark(&mut stages, "cursor fit", fitted.clone());
    Output { text: fitted, edits, stages }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(raw: &str) -> String {
        process(raw, &Options::light(), &Context::default()).text
    }

    fn kinds(out: &Output) -> Vec<&'static str> {
        out.stages.iter().map(|s| s.kind).collect()
    }

    #[test]
    fn transcript_stages_start_with_what_was_heard_and_end_with_what_is_inserted() {
        for raw in ["um so let's meet at three, actually four", "  hello there  ", "", "scratch that", "send it to Marcus no I mean Priya"] {
            let out = process(raw, &Options::light(), &Context::default());
            assert_eq!(out.stages.first().map(|s| (s.kind, s.text.as_str())), Some(("heard", raw.trim())), "{raw:?}");
            assert_eq!(out.stages.last().map(|s| s.text.as_str()), Some(out.text.as_str()), "{raw:?}");
            // Every stage changed the text.
            for pair in out.stages.windows(2) {
                assert_ne!(pair[0].text, pair[1].text, "{raw:?}");
            }
        }
    }

    #[test]
    fn transcript_stages_name_the_step_that_removed_the_words() {
        let out = process("um so let's meet at three, actually four", &Options::light(), &Context::default());
        let k = kinds(&out);
        assert_eq!(k.first(), Some(&"heard"));
        assert!(k.contains(&"filler words"), "{:?}", out.stages);
        assert!(k.contains(&"backtrack"), "{:?}", out.stages);
        // The filler goes in the filler stage, the corrected time in the backtrack stage.
        let fillers = out.stages.iter().find(|s| s.kind == "filler words").map(|s| s.text.to_lowercase()).unwrap_or_default();
        assert!(!fillers.contains("um "), "{fillers}");
        assert!(fillers.contains("three"), "{fillers}");
        let backtracked = out.stages.iter().find(|s| s.kind == "backtrack").map(|s| s.text.to_lowercase()).unwrap_or_default();
        assert!(!backtracked.contains("three"), "{backtracked}");

        let scratched = process("I will be late. Scratch that. I am on my way.", &Options::light(), &Context::default());
        assert!(kinds(&scratched).contains(&"backtrack"), "{:?}", scratched.stages);
        assert!(!scratched.text.to_lowercase().contains("late"), "{}", scratched.text);
    }

    #[test]
    fn transcript_stages_are_one_stage_when_nothing_changes() {
        let opts = Options { cleanup: Cleanup::None, ..Options::default() };
        let out = process("just these words", &opts, &Context::default());
        assert_eq!(out.stages, vec![Stage { kind: "heard", text: "just these words".into() }]);
    }

    #[test]
    fn the_brief_examples() {
        assert_eq!(run("um so let's meet at three, actually four"), "So let's meet at four.");
        let ctx = Context { names: vec!["Ashlee".into()], ..Default::default() };
        let out = process("hey Ashley can you send me the deck", &Options::light(), &ctx);
        assert_eq!(out.text, "Hey Ashlee can you send me the deck.");
        assert!(out.edits.contains(&"names from context"));
    }

    #[test]
    fn names_from_the_users_mac() {
        use crate::known::{Known, KnownKind, Lexicon};
        let known = vec![Known::new(KnownKind::Site, "DeltaMath"), Known::new(KnownKind::Person, "Ashlee Smith"), Known::new(KnownKind::App, "Notes")];
        let ctx = Context { known: Arc::new(known), lexicon: Some(Arc::new(Lexicon::from_lines("hey\ncan\nyou\nfinish\nmy\nhomework\nnotes\nin\nput\nit\nthe\ndelta\nmath"))), ..Default::default() };
        let out = process("hey Ashley can you finish my delta math homework", &Options::light(), &ctx);
        assert_eq!(out.text, "Hey Ashlee can you finish my DeltaMath homework.");
        assert!(out.edits.contains(&"names from your Mac"));
        // The user's dictionary still wins.
        let opts = Options { dictionary: vec![DictEntry { term: "Deltamath".into(), heard_as: None }], ..Options::light() };
        assert_eq!(process("my delta math homework", &opts, &ctx).text, "My Deltamath homework.");
        // An ordinary word that names an app stays a word.
        assert_eq!(process("put it in the notes", &Options::light(), &ctx).text, "Put it in the notes.");
    }

    #[test]
    fn a_name_learned_later_fixes_how_it_was_heard() {
        use crate::known::{Known, KnownKind, Lexicon};
        let lexicon = Some(Arc::new(Lexicon::from_lines("send\nthe\ndeck\nto\nme\nnumbers\nfor")));
        // Before Flow knows the name, the recognizer's spelling stays.
        let before = Context { lexicon: lexicon.clone(), known: Arc::new(vec![Known::new(KnownKind::App, "Notes")]), ..Default::default() };
        assert_eq!(process("send me the crillion deck", &Options::light(), &before).text, "Send me the crillion deck.");
        // After a folder named Krillion shows up, it is spelled the folder's way.
        let after = Context { lexicon, known: Arc::new(vec![Known::new(KnownKind::Place, "Krillion").weight(5)]), ..Default::default() };
        let out = process("send me the crillion deck", &Options::light(), &after);
        assert_eq!(out.text, "Send me the Krillion deck.");
        assert!(out.edits.contains(&"names from your Mac"));
        assert_eq!(process("the krillion numbers", &Options::light(), &after).text, "The Krillion numbers.");
        // A dictionary entry the user wrote for that sound still wins.
        let opts = Options { dictionary: vec![DictEntry { term: "Crillion Labs".into(), heard_as: Some("crillion".into()) }], ..Options::light() };
        assert_eq!(process("send me the crillion deck", &opts, &after).text, "Send me the Crillion Labs deck.");
    }

    #[test]
    fn corrections_the_way_people_say_them() {
        let ctx = Context { names: vec!["Ashlee".into()], ..Default::default() };
        let said = |raw: &str| process(raw, &Options::light(), &ctx);
        // A misheard "scratch that" with a restatement keeps the sentence and swaps the day.
        let out = said("Hey Ashley, um, our board meeting is actually Thursday. Actually, scrapped that. Uh, it's this Tuesday.");
        assert_eq!(out.text, "Hey Ashlee, our board meeting is this Tuesday.");
        assert!(out.edits.contains(&"backtrack"));
        assert_eq!(said("Our meeting is Thursday. Actually, it's Tuesday.").text, "Our meeting is Tuesday.");
        assert_eq!(said("Let's meet on Thursday. Scratch that. Friday.").text, "Let's meet on Friday.");
        assert_eq!(said("Send it at three. Make it four.").text, "Send it at four.");
        // No value to swap: the sentence goes, the greeting stays.
        assert_eq!(said("Hey Ashlee, the deck is ready. Scratch that. The memo is ready.").text, "Hey Ashlee, the memo is ready.");
        assert_eq!(said("I'll call you tonight. Strike that. I'll text you.").text, "I'll text you.");
        // An ordinary "actually" is not a correction.
        assert_eq!(said("It actually went well.").text, "It actually went well.");
    }

    #[test]
    fn web_addresses_stay_whole() {
        assert_eq!(run("YouTube.com"), "YouTube.com");
        assert_eq!(run("go to youtube dot com"), "Go to youtube.com.");
        assert_eq!(run("open docs dot google dot com please"), "Open docs.google.com please.");
        assert_eq!(run("email me at ada@example.com"), "Email me at ada@example.com.");
        assert_eq!(run("version 2.5 is out"), "Version 2.5 is out.");
        assert_eq!(run("she wore a polka dot dress"), "She wore a polka dot dress.");
    }

    #[test]
    fn questions_lists_and_commands() {
        assert_eq!(run("can we move the sync to friday"), "Can we move the sync to friday?");
        assert_eq!(
            run("thanks for the notes. three things first the budget second the timeline third the hiring plan"),
            "Thanks for the notes. Three things:\n1. The budget\n2. The timeline\n3. The hiring plan"
        );
        assert_eq!(run("dear team comma new paragraph the launch moved"), "Dear team,\n\nThe launch moved.");
    }

    #[test]
    fn none_level_keeps_words_but_applies_dictionary() {
        let opts = Options { cleanup: Cleanup::None, dictionary: vec![DictEntry { term: "FlowShip".into(), heard_as: Some("flow ship".into()) }], ..Default::default() };
        let out = process("um flow ship rocks", &opts, &Context::default());
        assert_eq!(out.text, "um FlowShip rocks");
    }

    #[test]
    fn style_and_cursor_are_last() {
        let opts = Options { tone: Some(Tone::Casual), ..Options::light() };
        let ctx = Context { before_cursor: "lol ok".into(), ..Default::default() };
        let out = process("see you soon", &opts, &ctx);
        assert_eq!(out.text, " see you soon");
    }

    /// Over two minutes of natural speech, full of words that once read as corrections or lists
    /// ("delete that file", "the first thing", "sorry about", "make that button"): nothing said may be lost.
    const LONG_DICTATION: &str = "Okay so um this is the update on the billing work for this week. \
The first thing is the invoice page, which was showing the wrong total whenever a coupon was applied. \
We found that the discount was applied twice, once in the cart and once in the invoice builder, so we moved it into the invoice builder only. \
Sorry about the delay on that one, it took longer than we planned because the tests were flaky. \
The second thing is the export. Finance asked us to add the tax number to every row, and they want the dates in the day month year format. \
Can you make that button on the export page say Download CSV instead of Export, because people keep missing it. \
We also need to delete that old migration file from last spring, it still creates a table nobody uses. \
Please don't forget that the auditors come on the fourteenth, so the report has to be ready two days before. \
You should ignore that warning in the build log for now, it is a known issue in the charting library and it does not affect anything. \
Never mind the cost of the extra database replica, we agreed it is worth it for the reporting queries. \
I also want to thank Priya and Marcus for staying late on Thursday to fix the payment retries. \
On the support side, we answered sixty two tickets, and most of them were about the new login screen. \
People are confused by the second password field, so design is going to look at it next sprint. \
For next week, the plan is to finish the refunds flow, write the help article for the export, and start on the annual pricing page. \
If anything here looks wrong, reply to this email and I will fix it before the review on Monday. \
Thanks everyone, and have a good weekend.";

    #[test]
    fn a_long_dictation_loses_nothing() {
        assert!(LONG_DICTATION.split_whitespace().count() > 300, "over two minutes of speech at 150 words a minute");
        for opts in [Options::light(), Options { app_kind: Some(AppKind::AiChat), prompt_agent: crate::prompt::Agent::ChatGpt, ..Options::light() }] {
            let out = process(LONG_DICTATION, &opts, &Context::default());
            let c = crate::faithful::coverage(&out.text, LONG_DICTATION);
            assert_eq!(c.missing, 0, "{:?} lost words:\n{}", opts.app_kind, out.text);
            assert_eq!(c.novel, 0, "{:?} added words:\n{}", opts.app_kind, out.text);
            assert!(out.text.chars().count() as f64 > LONG_DICTATION.chars().count() as f64 * 0.85, "{}", out.text);
        }
        // Plain dictation keeps the sentences that once vanished, word for word.
        let plain = process(LONG_DICTATION, &Options::light(), &Context::default()).text;
        for kept in [
            "make that button on the export page say Download CSV",
            "delete that old migration file from last spring",
            "don't forget that the auditors come on the fourteenth",
            "ignore that warning in the build log",
            "Never mind the cost of the extra database replica",
            "Sorry about the delay on that one",
            "The first thing is the invoice page",
        ] {
            assert!(plain.contains(kept), "{kept:?} not in:\n{plain}");
        }
    }

    #[test]
    fn smart_mode_switches_by_app() {
        let chat = Options { app_kind: Some(AppKind::AiChat), tone: Some(Tone::VeryCasual), ..Options::light() };
        let out = process("um I'm planning a trip to Lisbon in may. can you suggest a three day itinerary. keep it walkable", &chat, &Context::default());
        assert_eq!(out.text, "Suggest a three day itinerary.\n\nContext: I'm planning a trip to Lisbon in may.\n\nRequirements:\n- Keep it walkable");
        assert!(out.edits.contains(&"prompt mode"));
        // The agent picks the layout, and the tags and lines come through the rest of the pipeline whole.
        let codex = Options { app_kind: Some(AppKind::AiChat), prompt_agent: Agent::ClaudeCode, ..Options::light() };
        let out = process("um so the profile page is flaky. can you add a retry to fetch profile. don't touch the auth code", &codex, &Context { before_cursor: "> ".into(), ..Default::default() });
        assert_eq!(out.text, "Goal: Add a retry to fetch profile.\n\nContext: The profile page is flaky.\n\nConstraints:\n- Don't touch the auth code");
        let term = Options { app_kind: Some(AppKind::Terminal), ..Options::light() };
        assert_eq!(process("git status", &term, &Context::default()).text, "Git status");
        let off = Options { smart: false, ..Options::light() };
        let ctx = Context { names: vec!["Ashlee".into()], ..Default::default() };
        assert_eq!(process("hi Ashley", &off, &ctx).text, "Hi Ashley.");
    }

    #[test]
    fn snippets_expand_after_cleanup() {
        let opts = Options { snippets: vec![Snippet { trigger: "my calendar link".into(), expansion: "https://cal.example.com/me".into() }], ..Options::light() };
        let out = process("um here is my calendar link", &opts, &Context::default());
        assert_eq!(out.text, "Here is https://cal.example.com/me");
    }
}
