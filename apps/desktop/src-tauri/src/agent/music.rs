//! Obvious mode's recipes for Apple Music and the sound volume (macOS).
//! Each is fixed: no model plans it and nothing reads the screen.
//!
//! Playing from the catalog. Music's scripting only reaches the person's
//! own library, and a page in Music does not start by itself. A station
//! does: opening `music://music.apple.com/<country>/station/ra.<id>` in the
//! background starts the station of the song with that id, the song itself
//! first and music like it after. An artist's own station may start with
//! someone else, so an artist is started from their best-known song. So the
//! recipe finds the best match in Apple's public
//! search (itunes.apple.com, no account and no key; only the search words
//! go there), opens its station without bringing Music forward, and then
//! asks Music what is playing, so it can say what started or that nothing
//! did. A playlist is one of the person's own and plays through Music's
//! scripting.
//!
//! Pause, resume and skip are Music's own scripting commands; the volume is
//! the system's. Everything runs through `Host`, so tests use a fake.

use super::tools::{Host, RunOutput, StepOutcome};
use super::types::Args;
use flowship_core::known::squash;
use flowship_core::obvious::MusicKind;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SEARCH_TIMEOUT: Duration = Duration::from_secs(8);
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Music gets to start a station before the recipe says it did not.
const START_WAIT: Duration = Duration::from_secs(12);
/// Music keeps showing the track from before for a moment; past this, the same track playing counts.
const SAME_TRACK_AFTER: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(300);
/// One step of "turn it up" or "turn it down", out of 100.
const VOLUME_STEP: i32 = 10;
/// How many songs a search asks for. The answer has to fit what `Host::run` keeps of a program's output.
const SONGS: usize = 15;
/// How many songs of a genre's chart are asked for, so there is a fresh one to start from.
const CHART: usize = 10;
/// How many starts are tried before the recipe says what plays instead.
const TRIES: usize = 3;

/// Apple's genre ids for the kinds of music people ask for by name.
const GENRES: &[(&str, u32)] = &[
    ("blues", 2),
    ("comedy", 3),
    ("kids", 4),
    ("childrens", 4),
    ("classical", 5),
    ("country", 6),
    ("electronic", 7),
    ("electronica", 7),
    ("edm", 7),
    ("holiday", 8),
    ("christmas", 8),
    ("xmas", 8),
    ("opera", 9),
    ("jazz", 11),
    ("latin", 12),
    ("pop", 14),
    ("rnb", 15),
    ("randb", 15),
    ("soul", 15),
    ("soundtrack", 16),
    ("soundtracks", 16),
    ("dance", 17),
    ("hiphop", 18),
    ("rap", 18),
    ("alternative", 20),
    ("indie", 20),
    ("rock", 21),
    ("gospel", 22),
    ("christian", 22),
    ("reggae", 24),
    ("kpop", 51),
    ("instrumental", 53),
    ("metal", 1153),
    ("heavymetal", 1153),
];

/// What a station starts from: a song or an artist in Apple's catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seed {
    pub id: u64,
    /// "All I Want for Christmas Is You by Mariah Carey", or the artist's name.
    pub what: String,
}

/// What Music is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Player {
    playing: bool,
    track: String,
    artist: String,
    /// The track's genre as Music has it ("Christmas: Pop"); empty when it has none.
    genre: String,
}

impl Player {
    fn now(&self) -> String {
        match (self.track.is_empty(), self.artist.is_empty()) {
            (true, _) => String::new(),
            (false, true) => self.track.clone(),
            (false, false) => format!("{} by {}", self.track, self.artist),
        }
    }
}

/// Why Music's scripting did not answer.
#[derive(Debug, PartialEq, Eq)]
enum ScriptError {
    /// The person has not allowed FlowShip to control Music (Automation).
    NotAllowed,
    Other(String),
}

fn arg<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

fn not_allowed() -> String {
    format!("{} is not allowed to control Music. Allow it in System Settings, Privacy & Security, Automation.", crate::brand::app_name())
}

fn script(host: &dyn Host, source: &str, argv: &[&str]) -> Result<String, ScriptError> {
    let mut args = vec!["-e".to_string(), source.to_string()];
    args.extend(argv.iter().map(|a| a.to_string()));
    let out = host.run("osascript", &args, None, SCRIPT_TIMEOUT).map_err(ScriptError::Other)?;
    if out.timed_out {
        return Err(ScriptError::Other("Music did not answer in time.".into()));
    }
    if out.code != Some(0) {
        let problem = out.stderr.trim();
        return Err(if problem.contains("-1743") || problem.contains("Not authorized") { ScriptError::NotAllowed } else { ScriptError::Other(super::tools::clip(problem, 200)) });
    }
    Ok(out.stdout.trim_end_matches(['\n', '\r']).to_string())
}

const STATE: &str = r#"tell application "Music"
	set s to player state as text
	set t to ""
	set a to ""
	set g to ""
	try
		set t to name of current track
		set a to artist of current track
		set g to genre of current track
	end try
	return s & linefeed & t & linefeed & a & linefeed & g
end tell"#;

const PLAYLIST: &str = r#"on run argv
	set wanted to item 1 of argv
	tell application "Music"
		set found to (every user playlist whose name is wanted)
		if (count of found) is 0 then set found to (every user playlist whose name contains wanted)
		if (count of found) is 0 then return ""
		set p to item 1 of found
		play p
		return name of p
	end tell
end run"#;

fn player(host: &dyn Host) -> Result<Player, ScriptError> {
    let said = script(host, STATE, &[])?;
    let mut lines = said.lines();
    let playing = lines.next().is_some_and(|s| s.trim() == "playing");
    let mut next = || lines.next().unwrap_or_default().trim().to_string();
    Ok(Player { playing, track: next(), artist: next(), genre: next() })
}

/// Whether Music is open. Asking Music itself would open it.
pub fn music_running(host: &dyn Host) -> bool {
    host.run("pgrep", &["-x".to_string(), "Music".to_string()], None, Duration::from_secs(3)).is_ok_and(|out| out.code == Some(0))
}

/* ----------------------------------------------------------------- search */

/// The Apple Music storefront for this Mac's region ("us"), from a locale like "en_US".
pub fn storefront(locale: &str) -> String {
    let region: String = locale.split(['@', '.']).next().unwrap_or_default().rsplit(['_', '-']).next().unwrap_or_default().to_ascii_lowercase();
    if region.len() == 2 && region.chars().all(|c| c.is_ascii_lowercase()) && locale.contains(['_', '-']) { region } else { "us".into() }
}

fn country(host: &dyn Host) -> String {
    let locale = host.run("defaults", &["read".to_string(), "-g".to_string(), "AppleLocale".to_string()], None, Duration::from_secs(3)).map(|out| out.stdout).unwrap_or_default();
    storefront(locale.trim())
}

fn fetch(host: &dyn Host, args: Vec<String>) -> Result<Value, String> {
    const UNREACHABLE: &str = "Apple Music's search could not be reached. Check the internet connection.";
    let mut all = vec!["-sS".to_string(), "--fail".to_string(), "-m".to_string(), "6".to_string()];
    all.extend(args);
    let out: RunOutput = host.run("curl", &all, None, SEARCH_TIMEOUT)?;
    if out.timed_out || out.code != Some(0) {
        return Err(UNREACHABLE.into());
    }
    serde_json::from_str(&out.stdout).map_err(|_| "Apple Music's search gave an answer that could not be read.".to_string())
}

/// Apple's public search: songs or artists for `term` in one country's
/// catalog. `by_artist` reads the term as an artist's name only.
fn search(host: &dyn Host, country: &str, term: &str, entity: &str, limit: usize, by_artist: bool) -> Result<Vec<Value>, String> {
    let mut args = vec![
        "--get".to_string(),
        "https://itunes.apple.com/search".to_string(),
        "--data-urlencode".to_string(),
        format!("term={term}"),
        "-d".to_string(),
        "media=music".to_string(),
        "-d".to_string(),
        format!("entity={entity}"),
        "-d".to_string(),
        format!("limit={limit}"),
        "-d".to_string(),
        format!("country={}", country.to_ascii_uppercase()),
    ];
    if by_artist {
        args.extend(["-d".to_string(), "attribute=artistTerm".to_string()]);
    }
    Ok(fetch(host, args)?.get("results").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// The most played songs of a genre right now, from Apple's public chart.
fn top_of_genre(host: &dyn Host, country: &str, genre: u32) -> Result<Vec<Seed>, String> {
    let feed = fetch(host, vec![format!("https://itunes.apple.com/{country}/rss/topsongs/limit={CHART}/genre={genre}/json")])?;
    Ok(chart_seeds(&feed))
}

/// The songs of a chart feed, in order. One entry comes as an object, several as a list.
pub fn chart_seeds(feed: &Value) -> Vec<Seed> {
    let Some(entry) = feed.get("feed").and_then(|f| f.get("entry")) else { return Vec::new() };
    let one = |entry: &Value| {
        let label = |key: &str| entry.get(key).and_then(|v| v.get("label")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        let id = entry.get("id")?.get("attributes")?.get("im:id")?.as_str()?.parse().ok()?;
        let name = label("im:name")?;
        Some(Seed { id, what: label("im:artist").map_or_else(|| name.to_string(), |artist| format!("{name} by {artist}")) })
    };
    match entry.as_array() {
        Some(list) => list.iter().filter_map(one).collect(),
        None => one(entry).into_iter().collect(),
    }
}

/// The genre id for a kind of music by name: "jazz", "Hip-Hop", "R&B", "Christmas".
pub fn genre_id(name: &str) -> Option<u32> {
    let key = squash(&name.to_lowercase().replace('&', " and "));
    GENRES.iter().find(|(g, _)| *g == key).map(|(_, id)| *id)
}

/// Every name Flow has for a genre: a track fits when its own genre holds one of them.
fn genre_names(id: u32) -> Vec<&'static str> {
    GENRES.iter().filter(|(_, g)| *g == id).map(|(name, _)| *name).collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn song_seed(v: &Value) -> Option<Seed> {
    let id = v.get("trackId")?.as_u64()?;
    let (name, artist) = (text(v, "trackName"), text(v, "artistName"));
    (!name.is_empty() && v.get("isStreamable").and_then(Value::as_bool) != Some(false)).then(|| Seed { id, what: if artist.is_empty() { name.to_string() } else { format!("{name} by {artist}") } })
}

/// The artist whose name is the one asked for, letter for letter.
pub fn pick_artist(results: &[Value], name: &str) -> Option<Seed> {
    let key = squash(name);
    let the = format!("the{key}");
    let same = |v: &&Value| {
        let artist = squash(text(v, "artistName"));
        !key.is_empty() && (artist == key || artist == the)
    };
    results.iter().find(same).and_then(|v| Some(Seed { id: v.get("artistId")?.as_u64()?, what: text(v, "artistName").to_string() }))
}

/// The songs of a search, best first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranked {
    pub seeds: Vec<Seed>,
    /// How many of the first seeds are the very song that was asked for
    /// (its versions: the single, the album cut, a remaster). 0 for a kind
    /// of music, where any good start will do.
    pub same: usize,
}

/// How the recipe tells that what started is what was asked for. A station
/// started again within a short while begins with another song than its
/// own, and that song can be far from the request.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Check {
    /// Whatever starts is the best there is.
    Nothing,
    /// The song's title, squashed.
    Title(String),
    /// The artist's name, squashed.
    Artist(String),
    /// The names of the genre, squashed.
    Genre(Vec<&'static str>),
}

impl Check {
    fn fits(&self, now: &Player) -> bool {
        match self {
            Check::Nothing => true,
            Check::Title(title) => squash(&now.track).starts_with(title.as_str()),
            Check::Artist(artist) => squash(&now.artist).contains(artist.as_str()),
            // Music has no genre for some tracks: those are not turned away.
            Check::Genre(names) => now.genre.is_empty() || names.iter().any(|name| squash(&now.genre.replace('&', " and ")).contains(name)),
        }
    }
}

/// What a request can start from, best first, and how to tell it started right.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Choice {
    seeds: Vec<Seed>,
    check: Check,
}

/// The songs of a search, best first: by the artist asked for and with the
/// title asked for, then by that artist, then with that title, then in the
/// genre asked for, then the rest in Apple's own order. Songs that cannot
/// be streamed are left out.
pub fn rank_songs(results: &[Value], title: &str, artist: Option<&str>, genre: Option<&str>) -> Ranked {
    let title_key = squash(title);
    let titled = |v: &Value| !title_key.is_empty() && squash(text(v, "trackName")).starts_with(&title_key);
    let by = |v: &Value| artist.is_some_and(|a| squash(text(v, "artistName")).contains(&squash(a)));
    let in_genre = |v: &Value| genre.is_some_and(|g| squash(text(v, "primaryGenreName")).contains(&squash(g)));
    // Lower is better. A title alone is the song only when no artist was asked for.
    let tier = |v: &Value| match (by(v), titled(v), in_genre(v)) {
        (true, true, _) => 0,
        (true, false, _) => 1,
        (false, true, _) => 2,
        (false, false, true) => 3,
        _ => 4,
    };
    let mut ranked: Vec<(u8, Seed)> = results.iter().filter_map(|v| Some((tier(v), song_seed(v)?))).collect();
    ranked.sort_by_key(|(tier, _)| *tier);
    let is_it = if artist.is_some() { 0 } else { 2 };
    let same = if genre.is_some() { 0 } else { ranked.iter().filter(|(tier, _)| *tier == is_it).count() };
    Ranked { seeds: ranked.into_iter().map(|(_, seed)| seed).collect(), same }
}

/// An artist's best-known songs, to start from, and their own station last.
fn artist_choice(host: &dyn Host, country: &str, artist: Seed) -> Result<Choice, String> {
    let songs = search(host, country, &artist.what, "song", SONGS, true)?;
    let key = squash(&artist.what);
    let mut seeds: Vec<Seed> = songs.iter().filter(|v| squash(text(v, "artistName")).contains(&key)).filter_map(song_seed).collect();
    seeds.push(artist);
    Ok(Choice { seeds, check: Check::Artist(key) })
}

/// What to start a station from for this request.
fn resolve(host: &dyn Host, country: &str, query: &str, kind: MusicKind, artist: Option<&str>) -> Result<Choice, String> {
    let nothing = || format!("Apple Music has nothing for \u{201c}{query}\u{201d}.");
    let found = |seeds: Vec<Seed>, check: Check| if seeds.is_empty() { Err(nothing()) } else { Ok(Choice { seeds, check }) };
    match kind {
        MusicKind::Song => {
            let term = artist.map_or_else(|| query.to_string(), |a| format!("{query} {a}"));
            let mut ranked = rank_songs(&search(host, country, &term, "song", SONGS, false)?, query, artist, None);
            if ranked.same == 0 {
                // No song has that title: Apple's best match, as it is.
                return found(ranked.seeds, Check::Nothing);
            }
            ranked.seeds.truncate(ranked.same);
            found(ranked.seeds, Check::Title(squash(query)))
        }
        MusicKind::Artist => {
            let artists = search(host, country, query, "musicArtist", 5, false)?;
            // The name as said, or else Apple's first match for it.
            let artist = pick_artist(&artists, query)
                .or_else(|| artists.first().and_then(|v| Some(Seed { id: v.get("artistId")?.as_u64()?, what: text(v, "artistName").to_string() })).filter(|s| !s.what.is_empty()))
                .ok_or_else(nothing)?;
            artist_choice(host, country, artist)
        }
        MusicKind::Any | MusicKind::Genre | MusicKind::Playlist => {
            // A kind of music by name: a song from the top of its chart starts a station of that kind.
            if let Some(genre) = genre_id(query) {
                let seeds = top_of_genre(host, country, genre)?;
                if !seeds.is_empty() {
                    return Ok(Choice { seeds, check: Check::Genre(genre_names(genre)) });
                }
            }
            if let Some(artist) = pick_artist(&search(host, country, query, "musicArtist", 5, false)?, query) {
                return artist_choice(host, country, artist);
            }
            // "Play Abbey Road" may be an album or a mood as much as a song: any good start will do.
            let genre = (kind == MusicKind::Genre).then_some(query);
            found(rank_songs(&search(host, country, query, "song", SONGS, false)?, query, None, genre).seeds, Check::Nothing)
        }
    }
}

/* ------------------------------------------------------------------- play */

/// The stations started a short while ago, newest last. A station started
/// again soon begins with another song than its own, so a start that was
/// not used lately goes first.
static RECENT: Mutex<Vec<u64>> = Mutex::new(Vec::new());
const RECENT_KEPT: usize = 60;

/// `seeds` with the ones not started lately first, each group in its order.
pub fn fresh_first(seeds: &[Seed], recent: &[u64]) -> Vec<Seed> {
    let (fresh, used): (Vec<&Seed>, Vec<&Seed>) = seeds.iter().partition(|seed| !recent.contains(&seed.id));
    fresh.into_iter().chain(used).cloned().collect()
}

fn remember(recent: &Mutex<Vec<u64>>, id: u64) {
    let mut recent = recent.lock().unwrap_or_else(|p| p.into_inner());
    recent.retain(|r| *r != id);
    recent.push(id);
    let extra = recent.len().saturating_sub(RECENT_KEPT);
    recent.drain(..extra);
}

/// The station of a song or an artist, as an address Music opens and starts.
pub fn station_url(country: &str, id: u64) -> String {
    format!("music://music.apple.com/{country}/station/ra.{id}")
}

/// Waits until Music plays something new, and says what. `before` is what
/// it was doing when the recipe began.
fn wait_for_start(host: &dyn Host, before: &Player, wait: Duration, poll: Duration) -> Result<Option<Player>, ScriptError> {
    let started = Instant::now();
    loop {
        let now = player(host)?;
        let changed = now.track != before.track || now.artist != before.artist;
        // Music says "playing" a moment before it names the track.
        if now.playing && !now.track.is_empty() && (changed || started.elapsed() >= SAME_TRACK_AFTER.min(wait)) {
            return Ok(Some(now));
        }
        if started.elapsed() >= wait {
            return Ok(now.playing.then_some(now));
        }
        std::thread::sleep(poll);
    }
}

/// `music.play`: searches Apple Music and plays the best match.
pub fn play(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    play_within(host, args, &RECENT, START_WAIT, POLL)
}

fn play_within(host: &dyn Host, args: &Args, recent: &Mutex<Vec<u64>>, wait: Duration, poll: Duration) -> Result<StepOutcome, String> {
    let query = arg(args, "query").ok_or("The step is missing what to play.")?;
    if query.chars().count() > 120 || query.chars().any(char::is_control) {
        return Err("That does not look like something to play.".into());
    }
    let kind = MusicKind::parse(arg(args, "kind").unwrap_or_default());
    let label = arg(args, "label").unwrap_or(query);
    if kind == MusicKind::Playlist {
        return match script(host, PLAYLIST, &[query]) {
            Ok(name) if name.is_empty() => Err(format!("Your Music library has no playlist named \u{201c}{query}\u{201d}. To hear a kind of music instead, say it without the word playlist.")),
            Ok(name) => Ok(StepOutcome::done(format!("Playing your {name} playlist in Apple Music."))),
            Err(ScriptError::NotAllowed) => Err(not_allowed()),
            Err(ScriptError::Other(why)) => Err(format!("Apple Music did not play the playlist. {why}")),
        };
    }
    let country = country(host);
    let choice = resolve(host, &country, query, kind, arg(args, "artist"))?;
    let lately = recent.lock().unwrap_or_else(|p| p.into_inner()).clone();
    // What starts is checked against what was asked for. When a station starts with something else (it was
    // started a short while ago), the next best start is tried, a few times at most.
    let tries: Vec<Seed> = fresh_first(&choice.seeds, &lately).into_iter().take(if choice.check == Check::Nothing { 1 } else { TRIES }).collect();
    // What Music is doing now, to tell the new music from the old. Only when it is open: asking would open it.
    let mut before = if music_running(host) { player(host).ok().unwrap_or_default() } else { Player::default() };
    let mut other: Option<(Seed, Player)> = None;
    for seed in tries {
        // Always in the background: music needs no window, in Watch mode either.
        let opened = host.run("open", &["-g".to_string(), station_url(&country, seed.id)], None, Duration::from_secs(15))?;
        if opened.timed_out || opened.code != Some(0) {
            return Err("Apple Music did not open. Check that the Music app is on this Mac.".into());
        }
        remember(recent, seed.id);
        match wait_for_start(host, &before, wait, poll) {
            Ok(Some(now)) => {
                if choice.check.fits(&now) {
                    let first = now.now();
                    return Ok(StepOutcome::done(if first.is_empty() { format!("Playing {label} in Apple Music.") } else { format!("Playing {label} in Apple Music, starting with {first}.") }));
                }
                before = now.clone();
                other = Some((seed, now));
            }
            Ok(None) => return Err(format!("Apple Music opened {} but did not start playing. Playing from the catalog needs an Apple Music subscription and an internet connection.", seed.what)),
            // The station was opened; without Automation the recipe cannot check that it started.
            Err(ScriptError::NotAllowed) => return Ok(StepOutcome::done(format!("Asked Apple Music to play {label}. {}", not_allowed().replace("control Music", "check on Music")))),
            Err(ScriptError::Other(why)) => return Err(format!("Apple Music opened {} but did not say whether it is playing. {why}", seed.what)),
        }
    }
    // Music plays, but not what was asked for: said as it is.
    let (seed, now) = other.ok_or_else(|| format!("Apple Music has nothing for \u{201c}{query}\u{201d}."))?;
    Ok(StepOutcome::done(format!("Apple Music started the station of {} with {} first. It does not start with a song it played a short while ago.", seed.what, now.now())))
}

/* ---------------------------------------------------------------- control */

/// `music.control`: pause, resume, next, previous.
pub fn control(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    let action = arg(args, "action").ok_or("The step is missing what to do.")?;
    let command = match action {
        "pause" => "pause",
        "resume" => "play",
        "next" => "next track",
        "previous" => "previous track",
        other => return Err(format!("Music has no \u{201c}{other}\u{201d} command here.")),
    };
    if action != "resume" && !music_running(host) {
        return Err("Apple Music is not open, so there is nothing to pause or skip.".into());
    }
    let failed = |e: ScriptError| match e {
        ScriptError::NotAllowed => not_allowed(),
        ScriptError::Other(why) => format!("Apple Music did not do that. {why}"),
    };
    script(host, &format!("tell application \"Music\" to {command}"), &[]).map_err(failed)?;
    if action == "pause" {
        return Ok(StepOutcome::done("Paused the music."));
    }
    // Music takes a moment to move on.
    std::thread::sleep(if cfg!(test) { Duration::ZERO } else { Duration::from_millis(700) });
    let now = player(host).map_err(failed)?;
    if action == "resume" && !now.playing {
        return Err("Apple Music has nothing to carry on with. Say what you want to hear, like \u{201c}play some jazz\u{201d}.".into());
    }
    let playing = now.now();
    let lead = match action {
        "resume" => "Playing again",
        "next" => "Skipped to the next song",
        _ => "Went back to the previous song",
    };
    Ok(StepOutcome::done(if playing.is_empty() { format!("{lead}.") } else { format!("{lead}: {playing}.") }))
}

/* ----------------------------------------------------------------- volume */

/// `volume.set`: a level from 0 to 100, a step up or down, or mute.
pub fn volume(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    let run = |source: &str| match script(host, source, &[]) {
        Ok(said) => Ok(said),
        Err(ScriptError::NotAllowed) => Err("macOS did not let the volume be changed.".to_string()),
        Err(ScriptError::Other(why)) => Err(format!("The volume did not change. {why}")),
    };
    let current = || -> Result<i32, String> {
        run("output volume of (get volume settings)")?
            .trim()
            .parse::<i32>()
            .map_err(|_| "This sound output has no volume control on the Mac. Change the volume on the speaker or display itself.".to_string())
    };
    if let Some(level) = arg(args, "level") {
        let level: i32 = level.parse().ok().filter(|n| (0..=100).contains(n)).ok_or("The volume goes from 0 to 100.")?;
        current()?;
        run(&format!("set volume output volume {level}"))?;
        return Ok(StepOutcome::done(format!("Volume set to {level} percent.")));
    }
    match arg(args, "change").ok_or("The step is missing the volume to set.")? {
        "mute" => run("set volume with output muted").map(|_| StepOutcome::done("Muted the sound.")),
        "unmute" => run("set volume without output muted").map(|_| StepOutcome::done("The sound is back on.")),
        way @ ("up" | "down") => {
            let now = current()?;
            let next = (now + if way == "up" { VOLUME_STEP } else { -VOLUME_STEP }).clamp(0, 100);
            run(&format!("set volume output volume {next}"))?;
            Ok(StepOutcome::done(match (next == now, way) {
                (true, "up") => "The volume is already all the way up.".to_string(),
                (true, _) => "The volume is already all the way down.".to_string(),
                (false, _) => format!("Volume {way} to {next} percent."),
            }))
        }
        other => Err(format!("The volume has no \u{201c}{other}\u{201d} here.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::AppInfo;
    use serde_json::json;
    use std::path::Path;
    use std::sync::Mutex;

    /// A Mac that answers from a script: what each program prints, in order.
    #[derive(Default)]
    struct Mac {
        ran: Mutex<Vec<String>>,
        /// Answers for a program whose arguments contain the text, used once each, in order.
        answers: Mutex<Vec<(&'static str, RunOutput)>>,
    }

    fn says(text: &str) -> RunOutput {
        RunOutput { code: Some(0), stdout: text.to_string(), ..RunOutput::default() }
    }

    fn fails(text: &str) -> RunOutput {
        RunOutput { code: Some(1), stderr: text.to_string(), ..RunOutput::default() }
    }

    impl Mac {
        fn with(answers: Vec<(&'static str, RunOutput)>) -> Mac {
            Mac { answers: Mutex::new(answers), ..Mac::default() }
        }

        fn ran(&self) -> Vec<String> {
            self.ran.lock().unwrap().clone()
        }
    }

    impl Host for Mac {
        fn default_browser(&self) -> Option<AppInfo> {
            None
        }
        fn frontmost_app(&self) -> Option<AppInfo> {
            None
        }
        fn open_url(&self, _url: &str, _browser: Option<&str>, _background: bool) -> Result<(), String> {
            panic!("a music recipe opens nothing through the browser")
        }
        fn open_app(&self, _name: &str, _background: bool) -> Result<(), String> {
            panic!("a music recipe never brings an app up through open.app")
        }
        fn open_settings(&self, _target: &super::super::tools::SettingsTarget, _background: bool) -> Result<(), String> {
            panic!("a music recipe opens no settings")
        }
        fn run(&self, program: &str, args: &[String], _cwd: Option<&Path>, _timeout: Duration) -> Result<RunOutput, String> {
            let line = format!("{program} {}", args.join(" "));
            self.ran.lock().unwrap().push(line.clone());
            let mut answers = self.answers.lock().unwrap();
            match answers.iter().position(|(needle, _)| line.contains(needle)) {
                Some(at) => Ok(answers.remove(at).1),
                None => Ok(fails("no answer scripted")),
            }
        }
        fn front_window(&self) -> Option<super::super::types::Rect> {
            None
        }
    }

    fn args(pairs: &[(&str, &str)]) -> Args {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn songs() -> Value {
        json!({"results": [
            {"trackId": 1, "trackName": "Jazz (We've Got)", "artistName": "A Tribe Called Quest", "primaryGenreName": "Hip-Hop/Rap", "isStreamable": true},
            {"trackId": 2, "trackName": "Not For Streaming", "artistName": "Nobody", "primaryGenreName": "Jazz", "isStreamable": false},
            {"trackId": 3, "trackName": "So What", "artistName": "Miles Davis", "primaryGenreName": "Jazz", "isStreamable": true},
            {"trackId": 4, "trackName": "Hello", "artistName": "Lionel Richie", "primaryGenreName": "Pop", "isStreamable": true},
            {"trackId": 5, "trackName": "Hello", "artistName": "Adele", "primaryGenreName": "Pop", "isStreamable": true}
        ]})
    }

    fn ids(choice: &Ranked) -> Vec<u64> {
        choice.seeds.iter().map(|s| s.id).collect()
    }

    #[test]
    fn obvious_music_ranks_the_best_match_first() {
        let songs = songs();
        let results = songs["results"].as_array().unwrap();
        // A song by its artist first, whatever Apple lists first; the one that cannot be streamed is never offered.
        let hello = rank_songs(results, "Hello", Some("Adele"), None);
        assert_eq!(hello.seeds[0], Seed { id: 5, what: "Hello by Adele".into() });
        assert_eq!((ids(&hello), hello.same), (vec![5, 4, 1, 3], 1), "one version of the song itself, then the title by someone else");
        // A title alone: every song with that title is it, in Apple's order.
        let titled = rank_songs(results, "Hello", None, None);
        assert_eq!((ids(&titled), titled.same), (vec![4, 5, 1, 3], 2));
        // A kind of music: a song of that genre before a song with the word in its title, and nothing to check afterwards.
        let jazz = rank_songs(results, "jazz", None, Some("jazz"));
        assert_eq!((jazz.seeds[0].clone(), jazz.same), (Seed { id: 1, what: "Jazz (We've Got) by A Tribe Called Quest".into() }, 0));
        assert_eq!(rank_songs(results, "bebop", None, Some("jazz")).seeds[0], Seed { id: 3, what: "So What by Miles Davis".into() });
        // Nothing fits better: Apple's own order.
        assert_eq!(ids(&rank_songs(results, "something else", None, None)), vec![1, 3, 4, 5]);
        assert_eq!(rank_songs(&[], "x", None, None), Ranked::default());
        let artists = json!([{"artistId": 9, "artistName": "Taylor Swift DV"}, {"artistId": 10, "artistName": "Taylor Swift"}, {"artistId": 11, "artistName": "The Beatles"}]);
        let artists = artists.as_array().unwrap();
        assert_eq!(pick_artist(artists, "taylor swift"), Some(Seed { id: 10, what: "Taylor Swift".into() }));
        assert_eq!(pick_artist(artists, "Beatles"), Some(Seed { id: 11, what: "The Beatles".into() }));
        assert_eq!(pick_artist(artists, "Taylor"), None, "a part of a name is not the artist");
        // A start that was used a short while ago goes last.
        let seeds: Vec<Seed> = [1u64, 2, 3].iter().map(|id| Seed { id: *id, what: id.to_string() }).collect();
        let order = |recent: &[u64]| fresh_first(&seeds, recent).iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(order(&[]), vec![1, 2, 3]);
        assert_eq!(order(&[1]), vec![2, 3, 1]);
        assert_eq!(order(&[2, 1]), vec![3, 1, 2]);
        assert_eq!(order(&[1, 2, 3]), vec![1, 2, 3]);
        let kept = Mutex::new(Vec::new());
        (0..100u64).for_each(|id| remember(&kept, id));
        remember(&kept, 50);
        let kept = kept.into_inner().unwrap();
        assert_eq!((kept.len(), kept.last().copied()), (RECENT_KEPT, Some(50)));
    }

    #[test]
    fn obvious_music_genres_storefront_and_station() {
        assert_eq!(genre_id("Christmas"), Some(8));
        assert_eq!(genre_id("jazz"), Some(11));
        assert_eq!(genre_id("Hip-Hop"), Some(18));
        assert_eq!(genre_id("R&B"), Some(15));
        assert_eq!(genre_id("Taylor Swift"), None);
        assert_eq!(storefront("en_US"), "us");
        assert_eq!(storefront("de_DE@calendar=gregorian"), "de");
        assert_eq!(storefront("en-GB"), "gb");
        assert_eq!(storefront(""), "us");
        assert_eq!(storefront("en"), "us");
        assert_eq!(station_url("us", 585972803), "music://music.apple.com/us/station/ra.585972803");
        // The chart feed gives one entry as an object and several as a list.
        let entry = json!({"im:name": {"label": "All I Want for Christmas Is You"}, "im:artist": {"label": "Mariah Carey"}, "id": {"attributes": {"im:id": "585972803"}}});
        let want = vec![Seed { id: 585972803, what: "All I Want for Christmas Is You by Mariah Carey".into() }];
        assert_eq!(chart_seeds(&json!({"feed": {"entry": entry.clone()}})), want);
        assert_eq!(chart_seeds(&json!({"feed": {"entry": [entry]}})), want);
        assert_eq!(chart_seeds(&json!({"feed": {}})), Vec::new());
    }

    /// "Play some Christmas music" from start to end: the chart, the station opened in the background, and the check that it plays.
    #[test]
    fn obvious_music_plays_christmas_music_and_says_what_started() {
        let chart = json!({"feed": {"entry": [
            {"im:name": {"label": "All I Want for Christmas Is You"}, "im:artist": {"label": "Mariah Carey"}, "id": {"attributes": {"im:id": "585972803"}}},
            {"im:name": {"label": "Underneath the Tree"}, "im:artist": {"label": "Kelly Clarkson"}, "id": {"attributes": {"im:id": "720861445"}}}
        ]}});
        let mac = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("rss/topsongs", says(&chart.to_string())),
            ("pgrep", says("123\n")),
            ("player state", says("paused\nSleigh Ride\nThe Ronettes\n")),
            ("open -g", says("")),
            ("player state", says("paused\nSleigh Ride\nThe Ronettes\n")),
            ("player state", says("playing\nAll I Want for Christmas Is You\nMariah Carey\nChristmas: Pop\n")),
        ]);
        let recent = Mutex::new(Vec::new());
        let done = play_within(&mac, &args(&[("query", "Christmas"), ("kind", "genre"), ("label", "Christmas music")]), &recent, Duration::from_secs(2), Duration::ZERO).unwrap();
        assert!(done.ok);
        assert_eq!(done.result, "Playing Christmas music in Apple Music, starting with All I Want for Christmas Is You by Mariah Carey.");
        let ran = mac.ran();
        assert!(ran.iter().any(|r| r == "open -g music://music.apple.com/us/station/ra.585972803"), "{ran:?}");
        assert!(ran.iter().any(|r| r.contains("https://itunes.apple.com/us/rss/topsongs/limit=10/genre=8/json")), "{ran:?}");
        // Nothing is typed, clicked or brought forward: the only programs are these.
        assert!(ran.iter().all(|r| ["defaults ", "curl ", "pgrep ", "osascript ", "open -g "].iter().any(|p| r.starts_with(p))), "{ran:?}");
        assert!(ran.iter().all(|r| !r.contains("activate") && !r.contains("keystroke") && !r.contains("System Events")), "{ran:?}");
        // Asked again a moment later: the station of the first song would not start with it, so the next song of the chart starts.
        assert_eq!(*recent.lock().unwrap(), vec![585972803]);
        let again = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("rss/topsongs", says(&chart.to_string())),
            ("pgrep", says("123\n")),
            ("player state", says("paused\nAll I Want for Christmas Is You\nMariah Carey\n")),
            ("open -g", says("")),
            ("player state", says("playing\nUnderneath the Tree\nKelly Clarkson\nHoliday\n")),
        ]);
        let done = play_within(&again, &args(&[("query", "Christmas"), ("kind", "genre"), ("label", "Christmas music")]), &recent, Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(done.result, "Playing Christmas music in Apple Music, starting with Underneath the Tree by Kelly Clarkson.");
        assert!(again.ran().iter().any(|r| r == "open -g music://music.apple.com/us/station/ra.720861445"), "{:?}", again.ran());
    }

    /// A station that Apple Music starts with music of another kind (its own song was played a short while
    /// ago, in another session) is not passed off as Christmas music: the next song of the chart is tried.
    #[test]
    fn obvious_music_checks_that_the_kind_asked_for_is_what_started() {
        let chart = json!({"feed": {"entry": [
            {"im:name": {"label": "All I Want for Christmas Is You"}, "im:artist": {"label": "Mariah Carey"}, "id": {"attributes": {"im:id": "585972803"}}},
            {"im:name": {"label": "Underneath the Tree"}, "im:artist": {"label": "Kelly Clarkson"}, "id": {"attributes": {"im:id": "720861445"}}}
        ]}});
        let christmas = args(&[("query", "Christmas"), ("kind", "genre"), ("label", "Christmas music")]);
        let mac = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("rss/topsongs", says(&chart.to_string())),
            ("pgrep", fails("")),
            ("ra.585972803", says("")),
            ("player state", says("playing\n2 Become 1\nSpice Girls\nPop\n")),
            ("ra.720861445", says("")),
            ("player state", says("playing\nUnderneath the Tree\nKelly Clarkson\nHoliday\n")),
        ]);
        let done = play_within(&mac, &christmas, &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(done.result, "Playing Christmas music in Apple Music, starting with Underneath the Tree by Kelly Clarkson.");
        // Nothing of the kind starts: the line says what plays, not that Christmas music does.
        let mac = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("rss/topsongs", says(&chart.to_string())),
            ("pgrep", fails("")),
            ("ra.585972803", says("")),
            ("player state", says("playing\n2 Become 1\nSpice Girls\nPop\n")),
            ("ra.720861445", says("")),
            ("player state", says("playing\nStronger\nKelly Clarkson\nPop\n")),
        ]);
        let done = play_within(&mac, &christmas, &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(
            done.result,
            "Apple Music started the station of Underneath the Tree by Kelly Clarkson with Stronger by Kelly Clarkson first. It does not start with a song it played a short while ago."
        );
        // The genres as Music writes them.
        let fits = |names: Vec<&'static str>, genre: &str| Check::Genre(names).fits(&Player { playing: true, genre: genre.into(), ..Player::default() });
        assert!(fits(genre_names(8), "Christmas: Pop") && fits(genre_names(8), "Holiday") && !fits(genre_names(8), "Pop"));
        assert!(fits(genre_names(18), "Hip-Hop/Rap") && fits(genre_names(15), "R&B/Soul") && fits(genre_names(4), "Children's Music") && fits(genre_names(21), "Hard Rock"));
        assert!(fits(genre_names(11), ""), "a track with no genre is not turned away");
        assert!(
            Check::Artist("adele".into()).fits(&Player { artist: "Adele".into(), ..Player::default() })
                && !Check::Artist("adele".into()).fits(&Player { artist: "Sam Smith".into(), ..Player::default() })
        );
    }

    /// A song played a short while ago does not start its own station again: the song's other version is tried,
    /// and when that starts with something else too, the line says what plays, not that the song does.
    #[test]
    fn obvious_music_checks_that_the_song_asked_for_is_what_started() {
        let versions = json!({"results": [
            {"trackId": 21, "trackName": "Hello", "artistName": "Adele", "isStreamable": true},
            {"trackId": 22, "trackName": "Hello (Live)", "artistName": "Adele", "isStreamable": true},
            {"trackId": 23, "trackName": "Someone Like You", "artistName": "Adele", "isStreamable": true}
        ]});
        let hello = args(&[("query", "Hello"), ("kind", "song"), ("artist", "Adele"), ("label", "Hello by Adele")]);
        let second = Mac::with(vec![
            ("defaults read", says("en_US")),
            ("entity=song", says(&versions.to_string())),
            ("pgrep", fails("")),
            ("ra.21", says("")),
            ("player state", says("playing\nAll of Me\nJohn Legend\n")),
            ("ra.22", says("")),
            ("player state", says("playing\nHello (Live)\nAdele\n")),
        ]);
        let done = play_within(&second, &hello, &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(done.result, "Playing Hello by Adele in Apple Music, starting with Hello (Live) by Adele.");
        // Both versions start with something else: a song by the same artist with another title is not tried in its place.
        let neither = Mac::with(vec![
            ("defaults read", says("en_US")),
            ("entity=song", says(&versions.to_string())),
            ("pgrep", fails("")),
            ("ra.21", says("")),
            ("player state", says("playing\nAll of Me\nJohn Legend\n")),
            ("ra.22", says("")),
            ("player state", says("playing\nStay With Me\nSam Smith\n")),
        ]);
        let done = play_within(&neither, &hello, &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(done.result, "Apple Music started the station of Hello (Live) by Adele with Stay With Me by Sam Smith first. It does not start with a song it played a short while ago.");
        assert!(neither.ran().iter().all(|r| !r.contains("ra.23")), "{:?}", neither.ran());
    }

    #[test]
    fn obvious_music_plays_a_song_by_its_artist() {
        let mac = Mac::with(vec![
            ("defaults read", says("en_GB\n")),
            ("entity=song", says(&songs().to_string())),
            ("pgrep", fails("")),
            ("open -g", says("")),
            ("player state", says("playing\nHello\nAdele\n")),
        ]);
        let done = play_within(&mac, &args(&[("query", "Hello"), ("kind", "song"), ("artist", "Adele"), ("label", "Hello by Adele")]), &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO)
            .unwrap();
        assert_eq!(done.result, "Playing Hello by Adele in Apple Music, starting with Hello by Adele.");
        let ran = mac.ran();
        assert!(ran.iter().any(|r| r.contains("term=Hello Adele") && r.contains("country=GB")), "{ran:?}");
        assert!(ran.iter().any(|r| r == "open -g music://music.apple.com/gb/station/ra.5"), "{ran:?}");
        // Music was closed: it was not asked what it was playing before the station opened it.
        let open_at = ran.iter().position(|r| r.starts_with("open -g")).unwrap();
        assert!(ran[..open_at].iter().all(|r| !r.starts_with("osascript")), "{ran:?}");
    }

    /// "Play Taylor Swift": the artist is found by name and starts with a song of theirs.
    #[test]
    fn obvious_music_plays_an_artist_from_their_own_song() {
        let artists = json!({"results": [{"artistId": 159260351u64, "artistName": "Taylor Swift"}]});
        let theirs = json!({"results": [
            {"trackId": 7, "trackName": "A Cover", "artistName": "Someone Else", "isStreamable": true},
            {"trackId": 8, "trackName": "Shake It Off", "artistName": "Taylor Swift", "isStreamable": true}
        ]});
        let mac = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("entity=musicArtist", says(&artists.to_string())),
            ("attribute=artistTerm", says(&theirs.to_string())),
            ("pgrep", fails("")),
            ("open -g", says("")),
            ("player state", says("playing\nShake It Off\nTaylor Swift\n")),
        ]);
        let done = play_within(&mac, &args(&[("query", "Taylor Swift"), ("kind", "any"), ("label", "Taylor Swift")]), &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert_eq!(done.result, "Playing Taylor Swift in Apple Music, starting with Shake It Off by Taylor Swift.");
        assert!(mac.ran().iter().any(|r| r == "open -g music://music.apple.com/us/station/ra.8"), "{:?}", mac.ran());
        // No song of theirs in the search: their own station.
        let mac = Mac::with(vec![
            ("defaults read", says("en_US\n")),
            ("entity=musicArtist", says(&artists.to_string())),
            ("attribute=artistTerm", says(r#"{"results":[]}"#)),
            ("pgrep", fails("")),
            ("open -g", says("")),
            ("player state", says("playing\nwillow\nTaylor Swift\n")),
        ]);
        play_within(&mac, &args(&[("query", "Taylor Swift"), ("kind", "artist")]), &Mutex::new(Vec::new()), Duration::from_secs(2), Duration::ZERO).unwrap();
        assert!(mac.ran().iter().any(|r| r == "open -g music://music.apple.com/us/station/ra.159260351"), "{:?}", mac.ran());
    }

    /// A failure is said plainly, and nothing is opened when nothing was found.
    #[test]
    fn obvious_music_says_plainly_when_it_cannot_play() {
        let nothing = Mac::with(vec![("defaults read", says("en_US")), ("entity=musicArtist", says(r#"{"results":[]}"#)), ("entity=song", says(r#"{"results":[]}"#))]);
        let err = play_within(&nothing, &args(&[("query", "zzqqxx"), ("kind", "any")]), &Mutex::new(Vec::new()), Duration::from_secs(1), Duration::ZERO).unwrap_err();
        assert_eq!(err, "Apple Music has nothing for \u{201c}zzqqxx\u{201d}.");
        assert!(nothing.ran().iter().all(|r| !r.starts_with("open")), "nothing was opened");

        let offline = Mac::with(vec![("defaults read", says("en_US")), ("curl", RunOutput { code: Some(6), stderr: "curl: (6) Could not resolve host".into(), ..RunOutput::default() })]);
        let err = play_within(&offline, &args(&[("query", "zzqqxx"), ("kind", "any")]), &Mutex::new(Vec::new()), Duration::from_secs(1), Duration::ZERO).unwrap_err();
        assert_eq!(err, "Apple Music's search could not be reached. Check the internet connection.");

        // No subscription: the station opens and nothing starts.
        let silent =
            Mac::with(vec![("defaults read", says("en_US")), ("entity=song", says(&songs().to_string())), ("pgrep", fails("")), ("open -g", says("")), ("player state", says("stopped\n\n\n"))]);
        let err = play_within(&silent, &args(&[("query", "Hello"), ("kind", "song"), ("artist", "Adele")]), &Mutex::new(Vec::new()), Duration::ZERO, Duration::ZERO).unwrap_err();
        assert!(err.starts_with("Apple Music opened Hello by Adele but did not start playing."), "{err}");

        // Automation is off: the station was opened, and the line says what to allow.
        let unchecked = Mac::with(vec![
            ("defaults read", says("en_US")),
            ("entity=song", says(&songs().to_string())),
            ("pgrep", fails("")),
            ("open -g", says("")),
            ("player state", fails("execution error: Not authorized to send Apple events to Music. (-1743)")),
        ]);
        let done =
            play_within(&unchecked, &args(&[("query", "Hello"), ("kind", "song"), ("artist", "Adele"), ("label", "Hello by Adele")]), &Mutex::new(Vec::new()), Duration::from_secs(1), Duration::ZERO)
                .unwrap();
        assert!(done.result.starts_with("Asked Apple Music to play Hello by Adele."), "{}", done.result);
        assert!(done.result.contains("Automation"), "{}", done.result);

        assert!(play_within(&Mac::default(), &args(&[]), &Mutex::new(Vec::new()), Duration::ZERO, Duration::ZERO).is_err(), "nothing to play");
    }

    #[test]
    fn obvious_music_playlist_is_the_persons_own() {
        let mac = Mac::with(vec![("user playlist", says("Summer\n"))]);
        let done = play(&mac, &args(&[("query", "summer"), ("kind", "playlist")])).unwrap();
        assert_eq!(done.result, "Playing your Summer playlist in Apple Music.");
        // The name is an argument of the script, never part of its source.
        let ran = mac.ran();
        assert_eq!(ran.len(), 1);
        assert!(ran[0].ends_with(" summer") && ran[0].matches("summer").count() == 1, "{ran:?}");
        let none = Mac::with(vec![("user playlist", says(""))]);
        let err = play(&none, &args(&[("query", "Road Trip"), ("kind", "playlist")])).unwrap_err();
        assert!(err.starts_with("Your Music library has no playlist named \u{201c}Road Trip\u{201d}."), "{err}");
        let denied = Mac::with(vec![("user playlist", fails("Not authorized to send Apple events to Music. (-1743)"))]);
        assert!(play(&denied, &args(&[("query", "Summer"), ("kind", "playlist")])).unwrap_err().contains("Automation"));
    }

    #[test]
    fn obvious_music_controls_only_an_open_music_app() {
        let mac = Mac::with(vec![("pgrep", says("1")), ("to pause", says(""))]);
        assert_eq!(control(&mac, &args(&[("action", "pause")])).unwrap().result, "Paused the music.");
        assert_eq!(mac.ran(), vec!["pgrep -x Music".to_string(), "osascript -e tell application \"Music\" to pause".to_string()]);
        // Closed: nothing to pause, and Music is not opened to find out.
        let closed = Mac::with(vec![("pgrep", fails(""))]);
        assert_eq!(control(&closed, &args(&[("action", "pause")])).unwrap_err(), "Apple Music is not open, so there is nothing to pause or skip.");
        assert_eq!(closed.ran().len(), 1);
        let next = Mac::with(vec![("pgrep", says("1")), ("to next track", says("")), ("player state", says("playing\nwillow\nTaylor Swift\n"))]);
        assert_eq!(control(&next, &args(&[("action", "next")])).unwrap().result, "Skipped to the next song: willow by Taylor Swift.");
        let again = Mac::with(vec![("to play", says("")), ("player state", says("playing\nwillow\nTaylor Swift\n"))]);
        assert_eq!(control(&again, &args(&[("action", "resume")])).unwrap().result, "Playing again: willow by Taylor Swift.");
        let empty = Mac::with(vec![("to play", says("")), ("player state", says("stopped\n\n\n"))]);
        assert!(control(&empty, &args(&[("action", "resume")])).unwrap_err().starts_with("Apple Music has nothing to carry on with."));
        assert!(control(&Mac::default(), &args(&[("action", "delete everything")])).is_err());
    }

    #[test]
    fn obvious_volume_sets_steps_and_mutes() {
        let mac = Mac::with(vec![("get volume settings", says("32\n")), ("set volume output volume 50", says(""))]);
        assert_eq!(volume(&mac, &args(&[("level", "50")])).unwrap().result, "Volume set to 50 percent.");
        let up = Mac::with(vec![("get volume settings", says("95\n")), ("set volume output volume 100", says(""))]);
        assert_eq!(volume(&up, &args(&[("change", "up")])).unwrap().result, "Volume up to 100 percent.");
        let down = Mac::with(vec![("get volume settings", says("32\n")), ("set volume output volume 22", says(""))]);
        assert_eq!(volume(&down, &args(&[("change", "down")])).unwrap().result, "Volume down to 22 percent.");
        let top = Mac::with(vec![("get volume settings", says("100\n")), ("set volume output volume 100", says(""))]);
        assert_eq!(volume(&top, &args(&[("change", "up")])).unwrap().result, "The volume is already all the way up.");
        let mute = Mac::with(vec![("with output muted", says(""))]);
        assert_eq!(volume(&mute, &args(&[("change", "mute")])).unwrap().result, "Muted the sound.");
        let unmute = Mac::with(vec![("without output muted", says(""))]);
        assert_eq!(volume(&unmute, &args(&[("change", "unmute")])).unwrap().result, "The sound is back on.");
        // An output with no volume of its own (a display over HDMI) says so.
        let fixed = Mac::with(vec![("get volume settings", says("missing value\n"))]);
        assert!(volume(&fixed, &args(&[("level", "50")])).unwrap_err().starts_with("This sound output has no volume control"));
        assert_eq!(fixed.ran().len(), 1, "nothing was set");
        // Out of range, or not a number: nothing runs.
        let none = Mac::default();
        assert_eq!(volume(&none, &args(&[("level", "150")])).unwrap_err(), "The volume goes from 0 to 100.");
        assert!(volume(&none, &args(&[("level", "50; do shell script")])).is_err());
        assert!(volume(&none, &args(&[("change", "explode")])).is_err());
        assert!(volume(&none, &args(&[])).is_err());
        assert!(none.ran().is_empty());
    }

    /// The real thing, on this Mac: `cargo test -p flowship --offline live_obvious -- --ignored --nocapture --test-threads=1`.
    /// Plays for a moment, says what Music reported, and pauses straight away.
    #[test]
    #[ignore = "plays music on this Mac through the real Music app and the network"]
    fn live_obvious_music_plays_and_pauses() {
        let host = super::super::tools::SystemHost;
        let front_before = crate::platform::frontmost_app().name;
        // A kind of music, a song by its artist, an artist, and the same song asked for again straight away.
        for (query, kind, artist, label) in [
            ("Christmas", "genre", None, "Christmas music"),
            ("Yesterday", "song", Some("The Beatles"), "Yesterday by The Beatles"),
            ("Adele", "any", None, "Adele"),
            ("Yesterday", "song", Some("The Beatles"), "Yesterday by The Beatles"),
        ] {
            let mut a = args(&[("query", query), ("kind", kind), ("label", label)]);
            if let Some(artist) = artist {
                a.push(("artist".into(), artist.to_string()));
            }
            let started = Instant::now();
            let done = play(&host, &a);
            let took = started.elapsed();
            let now = player(&host);
            let paused = control(&host, &args(&[("action", "pause")]));
            println!("live: play {label}: {done:?} in {took:?}; Music said {now:?}; then {paused:?}");
            let done = done.expect("the recipe played");
            // What it says started is what Music says is playing.
            let now = now.expect("Music answered");
            assert!(now.playing, "Music was playing");
            assert!(done.result.contains(&now.now()), "{} / {now:?}", done.result);
            assert!(done.result.starts_with(&format!("Playing {label} in Apple Music, starting with ")) || done.result.starts_with("Apple Music started the station of "), "{}", done.result);
            if label == "Christmas music" && done.result.starts_with("Playing") {
                assert!(Check::Genre(genre_names(8)).fits(&now), "what started is Christmas music: {now:?}");
            }
            if label == "Adele" {
                assert!(done.result.ends_with("by Adele."), "an artist starts with a song of theirs: {}", done.result);
            }
            assert_eq!(paused.unwrap().result, "Paused the music.");
            // Music takes a moment to say so.
            let since = Instant::now();
            while player(&host).unwrap().playing && since.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(200));
            }
            assert!(!player(&host).unwrap().playing, "paused again");
        }
        assert_eq!(crate::platform::frontmost_app().name, front_before, "Music never came forward");
    }

    /// The volume recipe on this Mac: reads the level, sets the same level back, and leaves it as it was.
    #[test]
    #[ignore = "reads and sets the real sound volume on this Mac"]
    fn live_obvious_volume_sets_the_level_it_already_has() {
        let host = super::super::tools::SystemHost;
        let before = script(&host, "output volume of (get volume settings)", &[]).unwrap();
        let done = volume(&host, &args(&[("level", before.trim())])).unwrap();
        println!("live: volume was {before}; {done:?}");
        assert_eq!(done.result, format!("Volume set to {} percent.", before.trim()));
        assert_eq!(script(&host, "output volume of (get volume settings)", &[]).unwrap(), before);
    }
}
