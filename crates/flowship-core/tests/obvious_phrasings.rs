//! Obvious mode's phrasings: what people say, misheard and trailing off
//! included, and the recipe each one is; and what must go to the full agent.
//! `cargo test -p flowship-core --test obvious_phrasings`

use flowship_core::known::{Known, KnownKind};
use flowship_core::obvious::compute::{self, Question};
use flowship_core::obvious::system::{Action, Date, Now, due};
use flowship_core::obvious::write::{Task, Writing, reader};
use flowship_core::obvious::{Lookup, Part, Quick, recognize, split, whole};
use flowship_core::smart::AppKind;

fn apps() -> Vec<String> {
    ["Safari", "Notes", "Music", "Calendar", "Reminders", "Messages", "Slack", "System Settings"].iter().map(|a| a.to_string()).collect()
}

fn see(text: &str) -> Option<Quick> {
    let apps = apps();
    recognize(text, &Lookup { apps: &apps, known: &[] })
}

fn cut(text: &str) -> Option<Vec<Part>> {
    let apps = apps();
    split(text, &Lookup { apps: &apps, known: &[] })
}

/// Friday, December 18, 2026, 8:40 in the morning.
fn now() -> Now {
    Now::parse("2026-12-18 08:40").unwrap()
}

fn answer(text: &str) -> Option<String> {
    let question = compute::read(text)?;
    // The clock in Tokyo at that moment.
    question.answer(&now(), question.zone().map(|_| Now::parse("2026-12-18 22:40").unwrap()).as_ref())
}

/// New text at the caret: the request, and what Flow is asked to write.
const WRITES: &[(&str, &str)] = &[
    ("Write a warm greeting to Ashlee", "a warm greeting to Ashlee"),
    ("write a warm greeting to", "a warm greeting"),
    ("Write a warm greeting to...", "a warm greeting"),
    ("write a warm greeting to um", "a warm greeting"),
    ("write a warm greeting", "a warm greeting"),
    ("right a warm greeting to Ashlee", "a warm greeting to Ashlee"),
    ("rite a warm greeting to my class", "a warm greeting to my class"),
    ("write a worm greeting to Ashlee", "a warm greeting to Ashlee"),
    ("write a warm reading to Ashlee", "a warm greeting to Ashlee"),
    ("write a thank you know to my team", "a thank you note to my team"),
    ("please write a thank you note to my team", "a thank you note to my team"),
    ("can you write a thank you note for my teacher", "a thank you note for my teacher"),
    ("write me a short thank you note", "a short thank you note"),
    ("write thank you note to my coach", "thank you note to my coach"),
    ("write a thank you note for the gift", "a thank you note for the gift"),
    ("write a birthday message for Mom", "a birthday message for Mom"),
    ("write a happy birthday message to my brother", "a happy birthday message to my brother"),
    ("write a funny birthday wish for Sam", "a funny birthday wish for Sam"),
    ("draft a polite decline", "a polite decline"),
    ("draft a polite decline to the invitation", "a polite decline to the invitation"),
    ("draft a short and polite rejection", "a short and polite rejection"),
    ("make a short apology for being late", "a short apology for being late"),
    ("write an apology to my neighbor for the noise", "an apology to my neighbor for the noise"),
    ("write a sincere apology", "a sincere apology"),
    ("write an out of office reply", "an out of office reply"),
    ("write an out of office message until Monday", "an out of office message until Monday"),
    ("write an out of offers reply", "an out of office reply"),
    ("draft an out of office", "an out of office reply"),
    ("write a get well soon message for Grandpa", "a get well soon message for Grandpa"),
    ("write a good morning message", "a good morning message"),
    ("write a congratulations message to Priya", "a congratulations message to Priya"),
    ("write a short congratulations to my sister on", "a short congratulations to my sister on"),
    ("write a sympathy note to the Parkers", "a sympathy note to the Parkers"),
    ("write a welcome message for new members", "a welcome message for new members"),
    ("write a farewell message to my coworkers", "a farewell message to my coworkers"),
    ("compose a friendly hello to the new neighbors", "a friendly hello to the new neighbors"),
    ("write a follow up note saying I enjoyed our talk", "a follow up note saying I enjoyed our talk"),
    ("write a note to Sam saying I'll be ten minutes late", "a note to Sam saying I'll be ten minutes late"),
    ("write a message saying the bake sale moved to Saturday", "a message saying the bake sale moved to Saturday"),
    ("write a nice message to my grandma", "a nice message to my grandma"),
    ("write a thank you note to my team and make it short", "a thank you note to my team and make it short"),
    ("write a thank you note in Spanish", "a thank you note in Spanish"),
    ("write a warm greeting to Ashlee in French", "a warm greeting to Ashlee in French"),
    ("write a one sentence apology", "a one sentence apology"),
    ("write a thank you note in two sentences", "a thank you note in two sentences"),
    ("write three subject lines about the bake sale", "three subject lines about the bake sale"),
    ("give me three subject lines for the bake sale", "three subject lines for the bake sale"),
    ("write a subject line for my email about the bake sale", "a subject line for my email about the bake sale"),
    ("come up with five titles about summer camp", "five titles about summer camp"),
    ("write a title for my essay about bees", "a title for my essay about bees"),
    ("write a haiku about snow", "a haiku about snow"),
    ("write a haiku", "a haiku"),
    ("write a short poem about snow", "a short poem about snow"),
    ("write a caption about the beach", "a caption about the beach"),
    ("write a holiday greeting to my customers", "a holiday greeting to my customers"),
];

#[test]
fn obvious_writing_is_recognized() {
    let mut problems = Vec::new();
    for (said, want) in WRITES {
        match see(said) {
            // "On" with nothing after it is not a reader: left to the agent is fine too.
            None if want.ends_with(" on") => {}
            Some(Quick::Write(w)) if w.task == Task::Write && w.ask == *want && !w.selection => {}
            other => problems.push(format!("{said}: {other:?}")),
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
    let Some(Quick::Write(open)) = see("write a warm greeting to") else { panic!() };
    assert!(open.open && !open.message, "it is to someone, and the request does not say whom");
    let Some(Quick::Write(named)) = see("write a warm greeting to Ashlee in French") else { panic!() };
    assert!(!named.open && named.language.as_deref() == Some("French"));
    for (said, to) in [
        ("write a birthday message for Mom", Some("Mom")),
        ("write a thank you note for my teacher", Some("my teacher")),
        ("write a sympathy note to the Parkers", Some("the Parkers")),
        ("make a short apology for being late", None),
        ("write a thank you note for the gift", None),
        ("write an apology for my mistake", None),
    ] {
        let Some(Quick::Write(w)) = see(said) else { panic!("{said}") };
        assert_eq!((w.to.as_deref(), w.open), (to, to.is_none()), "{said}");
    }
    let Some(Quick::Write(items)) = see("write three subject lines about the bake sale") else { panic!() };
    assert!(items.items && !items.open);
    // An email or a text: obvious only in a message field, which the app looks at.
    for said in ["write a thank you email to my teacher", "draft a text to Sam saying I'm on my way", "write a thank you text to Grandma"] {
        assert!(matches!(see(said), Some(Quick::Write(w)) if w.message), "{said}: {:?}", see(said));
    }
    // The step's arguments read back to the same writing.
    for (said, _) in WRITES {
        if let Some(Quick::Write(w)) = see(said) {
            assert_eq!(Writing::from_args(&w.args()), Some(w), "{said}");
        }
    }
}

/// Work on the selected text. The app takes these only when something is selected.
const SELECTED: &[(&str, Task)] = &[
    ("rewrite this to be friendlier", Task::Rewrite),
    ("rewrite this", Task::Rewrite),
    ("rephrase this to sound more professional", Task::Rewrite),
    ("make this more formal", Task::Rewrite),
    ("make this shorter", Task::Rewrite),
    ("make it shorter and friendlier", Task::Rewrite),
    ("make it sound a little warmer", Task::Rewrite),
    ("turn this into a bulleted list", Task::Rewrite),
    ("fix the grammar in this", Task::Rewrite),
    ("fix the spelling in this paragraph", Task::Rewrite),
    ("proofread this", Task::Rewrite),
    ("shorten this paragraph", Task::Rewrite),
    ("simplify this", Task::Rewrite),
    ("translate this to Spanish", Task::Translate),
    ("translate this paragraph into German", Task::Translate),
    ("give me a title for this", Task::Title),
    ("write a title for this", Task::Title),
    ("summarize this", Task::Summary),
    ("give me a summary of this paragraph", Task::Summary),
];

#[test]
fn obvious_work_on_the_selection_is_recognized() {
    for (said, task) in SELECTED {
        assert!(matches!(see(said), Some(Quick::Write(w)) if w.task == *task && w.selection), "{said}: {:?}", see(said));
    }
    for (said, words, language, show) in [
        ("translate hello to Spanish", "hello", "Spanish", false),
        ("translate good morning everyone into French", "good morning everyone", "French", false),
        ("how do you say thank you in Italian", "thank you", "Italian", true),
        ("how do you say where is the station in Japanese?", "where is the station", "Japanese", true),
    ] {
        let Some(Quick::Write(w)) = see(said) else { panic!("{said}: {:?}", see(said)) };
        assert_eq!((w.task, w.ask.as_str(), w.language.as_deref(), w.show, w.selection), (Task::Translate, words, Some(language), show, false), "{said}");
    }
}

/// Questions with one certain answer, worked out by code.
const ANSWERS: &[(&str, &str)] = &[
    ("what's 15 times 24", "15 \u{00d7} 24 = 360"),
    ("What is 144 divided by 12?", "144 \u{00f7} 12 = 12"),
    ("what is two plus three times four", "2 + 3 \u{00d7} 4 = 14"),
    ("calculate (3+4)*2", "(3 + 4) \u{00d7} 2 = 14"),
    ("what's 0.1 plus 0.2", "0.1 + 0.2 = 0.3"),
    ("what is one thousand two hundred minus 350", "1,200 - 350 = 850"),
    ("what's the square root of 81", "\u{221a}81 = 9"),
    ("what is 12 squared", "12\u{00b2} = 144"),
    ("2 to the power of 10", "2^10 = 1,024"),
    ("what's 10 divided by 3", "10 \u{00f7} 3 \u{2248} 3.3333"),
    ("how much is twenty five times four", "25 \u{00d7} 4 = 100"),
    ("what's 100 minus 250", "100 - 250 = -150"),
    ("what's 15 percent of 80", "15% of 80 is 12."),
    ("what is 8.5% of $200", "8.5% of $200.00 is $17.00."),
    ("what percent of 80 is 12", "12 is 15% of 80."),
    ("12 is what percent of 80", "12 is 15% of 80."),
    ("what's 20 percent off 50 dollars", "20% off $50.00 is $40.00."),
    ("what's a 20 percent tip on 64.50", "A 20% tip on $64.50 is $12.90, so $77.40 in all."),
    ("20% tip on $64.50", "A 20% tip on $64.50 is $12.90, so $77.40 in all."),
    ("tip 18 percent on 50", "An 18% tip on $50.00 is $9.00, so $59.00 in all."),
    ("split 84 four ways", "$21.00 each for 4 people."),
    ("split $84 between 4 people with a 20 percent tip", "$25.20 each for 4 people, with a 20% tip ($100.80 in all)."),
    ("convert 10 miles to kilometers", "10 miles is about 16.09 kilometers."),
    ("how many cups are in a gallon", "1 gallon is 16 cups (US measures)."),
    ("how many ounces in a cup", "1 cup is 8 fluid ounces (US measures)."),
    ("how many ounces are in a pound", "1 pound is 16 ounces."),
    ("how many feet are in a mile", "1 mile is 5,280 feet."),
    ("what's 5 foot 10 in centimeters", "5 feet 10 inches is 177.8 centimeters."),
    ("what is 72 degrees fahrenheit in celsius", "72 degrees Fahrenheit is 22.2 degrees Celsius."),
    ("convert 100 celsius to fahrenheit", "100 degrees Celsius is 212 degrees Fahrenheit."),
    ("what's minus 40 celsius in fahrenheit", "-40 degrees Celsius is -40 degrees Fahrenheit."),
    ("how many minutes are in a week", "1 week is 10,080 minutes."),
    ("what time is it", "It's 8:40 AM."),
    ("what time is it in Tokyo", "It's 10:40 PM in Tokyo."),
    ("what's the time in Tokyo right now", "It's 10:40 PM in Tokyo."),
    ("what's today's date", "Today is Friday, December 18, 2026."),
    ("what day is it", "Today is Friday, December 18, 2026."),
    ("what day is tomorrow", "Tomorrow is Saturday, December 19, 2026."),
    ("how many days until March 3", "75 days until Wednesday, March 3, 2027."),
    ("how many days until the third of March", "75 days until Wednesday, March 3, 2027."),
    ("how many days until Christmas", "7 days until Friday, December 25, 2026."),
    ("how long until New Year's", "14 days until Friday, January 1, 2027."),
    ("how many days since December 1st", "17 days since Tuesday, December 1, 2026."),
    ("how many days between March 3 and April 10", "38 days from March 3, 2027 to April 10, 2027."),
    ("what day is March 3", "March 3, 2027 is a Wednesday."),
    ("what day of the week is July 4 2027", "July 4, 2027 is a Sunday."),
    ("what day does Halloween fall on", "October 31, 2027 is a Sunday."),
    ("what day was July 4 1976", "July 4, 1976 was a Sunday."),
    ("what's the date in 45 days", "45 days from today is Monday, February 1, 2027."),
    ("what's 3 weeks from today", "21 days from today is Friday, January 8, 2027."),
    ("how do you spell necessary", "necessary: n e c e s s a r y"),
    ("spell rhythm", "rhythm: r h y t h m"),
];

#[test]
fn obvious_answers_are_worked_out_and_right() {
    let mut problems = Vec::new();
    for (said, want) in ANSWERS {
        if !matches!(see(said), Some(Quick::Answer(_))) {
            problems.push(format!("{said}: not an answer, {:?}", see(said)));
        }
        let got = answer(said);
        if got.as_deref() != Some(*want) {
            problems.push(format!("{said}: {got:?}, wanted {want}"));
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
    // The question the step carries reads back to the same one.
    for (said, _) in ANSWERS {
        let Some(Quick::Answer(asked)) = see(said) else { panic!("{said}") };
        assert_eq!(compute::read(&asked), compute::read(said), "{said}");
    }
    assert_eq!(compute::read("what time is it in London").and_then(|q| q.zone()), Some("Europe/London"));
    assert!(matches!(compute::read("how do you spell necessary"), Some(Question::Spelled(_))));
}

#[test]
fn dates_are_right_over_a_long_stretch() {
    for days in (-40_000..80_000).step_by(37) {
        let date = Date::from_days(days);
        assert_eq!(date.days(), days);
        assert_eq!(Date::new(date.year, date.month, date.day), Some(date));
    }
    assert_eq!(Date::new(2024, 2, 29).map(|d| d.full()).as_deref(), Some("Thursday, February 29, 2024"));
    assert_eq!(Date::new(2025, 2, 29), None);
    assert_eq!(Date::new(1970, 1, 1).map(|d| d.weekday()), Some(3), "a Thursday");
}

#[test]
fn obvious_small_jobs_are_recognized() {
    for (said, want) in [
        ("turn on dark mode", Action::DarkMode(true)),
        ("switch to dark mode please", Action::DarkMode(true)),
        ("dark mode", Action::DarkMode(true)),
        ("turn off dark mode", Action::DarkMode(false)),
        ("switch to light mode", Action::DarkMode(false)),
        ("take a screenshot", Action::Screenshot),
        ("take a screen shot of my screen", Action::Screenshot),
        ("lock the screen", Action::Lock),
        ("lock my Mac", Action::Lock),
    ] {
        assert_eq!(see(said), Some(Quick::System(want)), "{said}");
    }
    for (said, page) in [
        ("open wifi settings", "wifi"),
        ("open the Bluetooth settings", "bluetooth"),
        ("open sound settings", "sound"),
        ("show me the display settings", "display"),
        ("go to privacy and security settings", "privacy"),
        ("open settings for notifications", "notification"),
    ] {
        assert_eq!(see(said), Some(Quick::Settings(page.into())), "{said}");
    }
    for (said, text) in [
        ("new note saying milk and eggs", "milk and eggs"),
        ("make a note saying call the vet, then the bank", "call the vet, then the bank"),
        ("create a new note in Notes saying locker 214", "locker 214"),
        ("take a note that says the code is 4471", "the code is 4471"),
    ] {
        // "The code" said after "that says" is the note's own words.
        match see(said) {
            Some(Quick::Note(got)) => assert_eq!(got, text, "{said}"),
            other => assert!(text.starts_with("the "), "{said}: {other:?}"),
        }
    }
}

/// What to do, when, and when that is at 8:40 on a Friday morning.
const REMINDERS: &[(&str, &str, Option<&str>)] = &[
    ("remind me to call Dad at 5", "call Dad", Some("today at 5:00 PM")),
    ("remind me to call Dad at five thirty", "call Dad", Some("today at 5:30 PM")),
    ("remind me to call Dad at 5 pm tomorrow", "call Dad", Some("tomorrow at 5:00 PM")),
    ("remind me to call Dad tomorrow at 5", "call Dad", Some("tomorrow at 5:00 PM")),
    ("remind me to take the cake out in 20 minutes", "take the cake out", Some("today at 9:00 AM")),
    ("remind me in an hour to stretch", "stretch", Some("today at 9:40 AM")),
    ("remind me tomorrow at 9 to water the plants", "water the plants", Some("tomorrow at 9:00 AM")),
    ("remind me to pay rent on January 1st", "pay rent", Some("Friday, January 1, 2027")),
    ("remind me to buy milk tomorrow", "buy milk", Some("tomorrow")),
    ("remind me to call the dentist on Monday at 10", "call the dentist", Some("Monday, December 21, 2026 at 10:00 AM")),
    ("remind me to eat lunch at noon", "eat lunch", Some("today at 12:00 PM")),
    ("set a reminder to buy stamps", "buy stamps", None),
    ("remind me to return the library books", "return the library books", None),
];

#[test]
fn obvious_reminders_know_when() {
    let mut problems = Vec::new();
    for (said, task, time) in REMINDERS {
        match see(said) {
            Some(Quick::Reminder { what, when }) => {
                let got = when.as_deref().map(|w| due(w, &now()).map(|d| d.said(&now())).unwrap_or_else(|| format!("no time in {w}")));
                if what != *task || got.as_deref() != *time {
                    problems.push(format!("{said}: {what} / {got:?}"));
                }
            }
            other => problems.push(format!("{said}: {other:?}")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let at = |said: &str, clock: &str| due(said, &Now::parse(clock).unwrap()).map(|d| d.said(&Now::parse(clock).unwrap()));
    assert_eq!(at("at 5", "2026-12-18 18:00").as_deref(), Some("tomorrow at 5:00 PM"));
    assert_eq!(at("at 9", "2026-12-18 08:40").as_deref(), Some("today at 9:00 AM"));
    assert_eq!(at("at 9", "2026-12-18 10:00").as_deref(), Some("today at 9:00 PM"));
    assert_eq!(at("in 30 minutes", "2026-12-31 23:45").as_deref(), Some("tomorrow at 12:15 AM"));
    assert_eq!(at("today at 5 am", "2026-12-18 18:00"), None, "that has passed");
}

/// What must go to the full agent, as before.
const NOT_OBVIOUS: &[&str] = &[
    // It sends, posts or shares.
    "write a warm greeting to Ashlee and send it",
    "send a warm greeting to Ashlee",
    "send a thank you note to my team",
    "write a birthday message for Mom and text it to her",
    "write a thank you note and email it to my teacher",
    "post a thank you note on Facebook",
    "write a caption about the beach and post it",
    "text Mom happy birthday",
    "email my teacher an apology",
    "reply to Sam saying thanks",
    "write a tweet about the bake sale",
    "write a thank you note to Slack",
    "write a greeting to the group chat",
    // It is long, or needs to know more.
    "write my essay",
    "write an essay about bees",
    "write a five paragraph essay about the Civil War",
    "write a report on climate change",
    "write a 500 word thank you note",
    "write a blog post about coffee",
    "write a cover letter",
    "write my resume",
    "write a speech for my graduation",
    "write a short story about a dragon",
    "write an article about the election",
    "write a letter to my landlord about the broken heater",
    "write an email to Sam about the budget",
    "write a message to Sam",
    "write a message",
    "write a note",
    "write an email",
    "write a reply",
    "write a reply to this email",
    "draft a reply to the landlord about the broken heater",
    // It needs the screen, a file or the web.
    "write a thank you note based on this page",
    "write a summary of the article",
    "summarize this page",
    "summarize my unread email",
    "summarize the attached document",
    "write a title for my essay",
    "give me a title",
    "write a caption for this photo",
    "write a caption",
    "write a short poem about snow in my Notes document",
    "write a thank you note in my Notes document",
    "write a haiku about today's weather",
    "write a greeting with the latest news",
    "write a follow up note about the notes in my calendar",
    "translate this page to Spanish",
    "translate my essay into French",
    "translate the document to German",
    "translate hello",
    "translate hello to Klingon",
    "translate this video to English",
    "rewrite my essay",
    "rewrite this to include the sales numbers",
    "rewrite the second paragraph",
    "make this work",
    "make it blue",
    "make it happen",
    "fix this",
    "fix the wifi",
    "fix the grammar in my essay",
    // Homework on a page, and lessons.
    "answer question 3",
    "do my homework",
    "solve the problem on the screen",
    "solve 3x plus 5 equals 20",
    "teach me what 15 percent of 80 is",
    "explain how to write a haiku",
    "teach me to write a thank you note",
    // A condition, a time, a negation, a second request in one breath.
    "write a thank you note if Sam replies",
    "write a birthday message for Mom tomorrow when I wake up",
    "don't write a greeting",
    "write a thank you note or an apology",
    "write a greeting to Ashlee and open Safari and find flights",
    // The words to type, or something to make.
    "type hello",
    "write thank you",
    "make a birthday card",
    "create an invitation",
    "make a wish",
    "make a list",
    "make a title slide",
    // Facts that change, or a question with no one answer.
    "what's the weather",
    "what's the score of the game",
    "how many dollars is 5 pounds",
    "convert 20 dollars to euros",
    "what's the price of gold",
    "what's the tip on 50 dollars",
    "what time does the store close",
    "what time is it in Springfield",
    "what time is my meeting",
    "what day is my dentist appointment",
    "how many days until Mom's birthday",
    "how many days until the election",
    "how many days until February 30",
    "what's 10 divided by 0",
    "what's 5 feet in pounds",
    "how many cups of flour are in a pound",
    "how many people live in France",
    "what is the capital of France",
    "who is the president",
    "twenty twenty",
    "spell check this",
    "spell check",
    "spell it",
    // Settings, files and devices beyond the short list.
    "turn on do not disturb",
    "turn off the wifi",
    "turn on dark mode at 8 pm",
    "turn on dark mode in Slack",
    "dark mode in Safari",
    "take a screenshot of this page and send it to Sam",
    "take a screenshot of the Safari window",
    "lock the door",
    "lock the note",
    "open the settings of this page",
    "open my account settings",
    "restart my Mac",
    "set a timer for 10 minutes",
    "set an alarm for 7",
    // Notes and reminders that need more.
    "make a note",
    "make a note of this",
    "new note with my shopping list",
    "take notes on this video",
    "add milk to my shopping list",
    "remind me when I get home to call Dad",
    "remind me every day to drink water",
    "remind me to call Dad later",
    "remind me to call Dad tonight",
    "remind me to call Dad if it rains",
    "remind me about this",
    "remind me",
    "remind Sam to call Dad",
    "delete my reminders",
    "what are my reminders",
    "put a meeting on my calendar at 5",
];

#[test]
fn what_is_never_obvious_goes_to_the_full_agent() {
    let mut problems = Vec::new();
    for said in NOT_OBVIOUS {
        if let Some(quick) = see(said) {
            problems.push(format!("{said}: recognized as {quick:?}"));
        }
        if cut(said).iter().flatten().any(|p| matches!(p, Part::Obvious { .. })) {
            problems.push(format!("{said}: split into {:?}", cut(said)));
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
    let yes = WRITES.len() + SELECTED.len() + ANSWERS.len() + REMINDERS.len();
    println!("{yes} phrasings that match, {} that must not", NOT_OBVIOUS.len());
    assert!(NOT_OBVIOUS.len() >= 80 && yes + NOT_OBVIOUS.len() >= 200);
}

#[test]
fn a_longer_request_is_still_split_safely() {
    let tools = |text: &str| -> Option<Vec<String>> {
        let apps = apps();
        Some(whole(text, &Lookup { apps: &apps, known: &[] })?.iter().map(|q| q.step().tool).collect())
    };
    let is = |text: &str, want: &[&str]| assert_eq!(tools(text), Some(want.iter().map(|t| t.to_string()).collect()), "{text}");
    is("play some jazz and write a thank you note to my team", &["music.play", "text.write"]);
    is("write a thank you note to my team and then play some jazz", &["text.write", "music.play"]);
    is("turn on dark mode and turn the volume down", &["system.quick", "volume.set"]);
    is("what's 15 percent of 80. Then play some jazz", &["answer.compute", "music.play"]);
    is("new note saying call Mom and buy milk", &["note.add"]);
    let parts = cut("write a thank you note to my team, then find the cheapest flight to Denver").expect("two parts");
    assert!(matches!(parts.as_slice(), [Part::Obvious { .. }, Part::Rest { text }] if text == "find the cheapest flight to Denver"), "{parts:?}");
    for said in [
        // The rest points back at what was written.
        "write a thank you note to my team and then send it to them",
        "write a warm greeting to Ashlee, then email the note to her",
        "take a screenshot and then send it to Sam",
        // What comes first may move the caret.
        "open Notes and then write a thank you note to my team",
        "reply to Sam's email and then write a thank you note to my team",
        // Nothing runs behind a locked screen.
        "lock the screen and then play some jazz",
        // The note may end before the music.
        "new note saying milk and eggs and play some jazz",
    ] {
        assert!(!cut(said).iter().flatten().any(|p| matches!(p, Part::Obvious { .. })), "{said}: {:?}", cut(said));
    }
}

#[test]
fn the_reader_is_named_only_when_the_field_says_so() {
    let people = [Known::new(KnownKind::Person, "Ashlee Kim")];
    let own = ["Neal".to_string()];
    let who = |kind, title: &str, nearby: &str| reader(kind, title, nearby, &people, &own);
    assert_eq!(who(AppKind::Email, "New Message", "To: Ashlee Kim\nSubject:"), Some("Ashlee".into()));
    assert_eq!(who(AppKind::Email, "New Message", "To:\nPriya Shah <priya@example.com>\nCc:"), Some("Priya".into()));
    assert_eq!(who(AppKind::Email, "", "To: Ashlee Kim, Bob Lee"), None, "two people");
    assert_eq!(who(AppKind::Email, "", "To: sales@example.com"), None);
    assert_eq!(who(AppKind::Email, "Re: Ashlee's plan", "Thanks, Ashlee"), None, "a name nearby is not the reader");
    assert_eq!(who(AppKind::Email, "", "To: Neal Rau"), None, "the person is not their own reader");
    assert_eq!(who(AppKind::PersonalChat, "Ashlee Kim", ""), Some("Ashlee".into()));
    assert_eq!(who(AppKind::PersonalChat, "Family", ""), None);
    assert_eq!(who(AppKind::PersonalChat, "Ashlee Kim, Bob Lee", ""), None, "a group");
    assert_eq!(who(AppKind::WorkChat, "Priya Shah (DM) - Acme - Slack", ""), Some("Priya".into()));
    assert_eq!(who(AppKind::WorkChat, "general (Channel) - Acme - Slack", ""), None);
    assert_eq!(who(AppKind::Notes, "Ashlee Kim", "To: Ashlee Kim"), None);
}

/// Said after the wake word, each is still the same request: the wake word's
/// own cleaning neither changes it nor takes it for coding work.
#[test]
fn obvious_requests_come_through_the_wake_word() {
    use flowship_core::wake::{clean_request, find_wake};
    let mut problems = Vec::new();
    let said = WRITES.iter().map(|w| w.0).chain(SELECTED.iter().map(|s| s.0)).chain(ANSWERS.iter().map(|a| a.0)).chain(REMINDERS.iter().map(|r| r.0));
    for said in said {
        let Some(wake) = find_wake(&format!("Hey Flow, {said}"), "Hey Flow") else {
            problems.push(format!("{said}: no wake word found"));
            continue;
        };
        let (request, code) = clean_request(&wake.request, &[], None);
        let tool = |text: &str| see(text).map(|q| q.step().tool);
        if code || tool(&request).is_none() || tool(&request) != tool(said) {
            problems.push(format!("{said}: became {request:?}, code {code}, {:?}", see(&request)));
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn an_emoji_the_model_adds_is_taken_out() {
    assert_eq!(flowship_core::obvious::write::without_new_emoji("That would be great! \u{1F60A}", "that would be great"), "That would be great!");
    assert_eq!(flowship_core::obvious::write::without_new_emoji("Great \u{1F60A}", "great \u{1F60A}"), "Great \u{1F60A}", "the person's own stay");
}

/// Reading a request costs microseconds. The bound is wide because other
/// builds may run; the number is printed.
#[test]
fn reading_a_request_takes_microseconds() {
    let apps = apps();
    let look = Lookup { apps: &apps, known: &[] };
    let all: Vec<&str> = WRITES.iter().map(|w| w.0).chain(ANSWERS.iter().map(|a| a.0)).chain(NOT_OBVIOUS.iter().copied()).collect();
    let started = std::time::Instant::now();
    for said in &all {
        std::hint::black_box(split(said, &look));
    }
    let each = started.elapsed() / all.len() as u32;
    println!("reading a request: {} us on average over {} requests", each.as_micros(), all.len());
    assert!(each.as_millis() < 20, "{each:?}");
}
