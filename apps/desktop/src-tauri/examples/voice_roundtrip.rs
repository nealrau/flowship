//! Says a list of hard words and sentences with the real voice worker, writes
//! down what the app's own speech model heard, and scores the two (docs/voices.md).
//! Nothing is played.
//!
//! The list is one line each: the text as Flow writes it, a tab, and the words
//! a person would say for it. Both sides are scored as lowercase words with
//! spelled letters joined ("a p i" and "API" are one word), numbers as words,
//! and word breaks ignored when that is the only difference ("data base").
//!
//! cargo run -p flowship --example voice_roundtrip -- <voice worker> <phonon dir> <parakeet.gguf> <list.tsv>
//!   [--voices hadley,zoey] [--as-is] [--params '{"temperature":0.3}'] [--out results.tsv] [--wav dir]
//!
//! `--as-is` sends the text the way builds before the spoken form did.

use flowship_core::spoken;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use transcribe_cpp::{Model, RunOptions, Session, TimestampKind};

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
    rate: f64,
}

impl Worker {
    fn start(binary: &str, dir: &str) -> Worker {
        let mut child = Command::new(binary).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("the voice worker");
        let (stdin, stdout) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        let mut worker = Worker { child, stdin, stdout, id: 0, rate: 24_000.0 };
        let (loaded, _) = worker.call("load", json!({ "dir": dir }));
        worker.rate = loaded["sampleRate"].as_f64().expect("a sample rate");
        worker
    }

    /// Sends one request and reads to its answer, with the audio that came before it.
    fn call(&mut self, method: &str, params: Value) -> (Value, Vec<f32>) {
        self.id += 1;
        writeln!(self.stdin, "{}", json!({ "id": self.id, "method": method, "params": params })).unwrap();
        let mut audio = Vec::new();
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "the worker stopped");
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["event"] == "audio" {
                let bytes = decode(message["data"]["pcm"].as_str().unwrap());
                audio.extend(bytes.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0));
            } else if message["id"] == self.id {
                assert!(message.get("error").is_none(), "{message}");
                return (message["result"].clone(), audio);
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Standard base64.
fn decode(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut held) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        bits = (bits << 6) | u32::from(value(c));
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
}

/// What builds before the spoken form sent: marks taken out wherever they stood.
fn before(text: &str) -> String {
    let text: String = text
        .replace("https://", "")
        .split('/')
        .take(if text.contains("https://") { 1 } else { usize::MAX })
        .collect::<Vec<_>>()
        .join("/")
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '#' | '>'))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// To the 16 kHz the speech model takes, with a windowed sinc, and a little quiet on each side.
fn to_16k(samples: &[f32], rate: f64) -> Vec<f32> {
    const HALF: isize = 16;
    let step = rate / 16_000.0;
    let cutoff = (1.0 / step).min(1.0) * 0.95;
    let n = (samples.len() as f64 / step) as usize;
    let pad = vec![0.0f32; 4_000];
    let body = (0..n).map(|i| {
        let at = i as f64 * step;
        let first = at.floor() as isize - HALF + 1;
        let (mut sum, mut weight) = (0.0, 0.0);
        for k in first..first + 2 * HALF {
            let d = at - k as f64;
            let x = std::f64::consts::PI * d * cutoff;
            let h = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x } * (0.5 + 0.5 * (std::f64::consts::PI * d / HALF as f64).cos());
            sum += h * f64::from(usize::try_from(k).ok().and_then(|k| samples.get(k)).copied().unwrap_or(0.0));
            weight += h;
        }
        (sum / weight) as f32
    });
    pad.iter().copied().chain(body).chain(pad.iter().copied()).collect()
}

/// Words for scoring: spoken form, lowercase, no punctuation, spelled letters joined.
fn words(text: &str) -> Vec<String> {
    let said = spoken::say(text).text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let plain: String = said.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let mut out: Vec<String> = Vec::new();
    let mut spelling = false;
    for word in plain.split_whitespace() {
        let letter = word.chars().count() == 1;
        match out.last_mut() {
            Some(last) if letter && spelling => last.push_str(word),
            _ => out.push(word.to_string()),
        }
        spelling = letter;
    }
    out
}

/// Words wrong between what was meant and what was heard.
fn errors(meant: &[String], heard: &[String]) -> usize {
    if meant.concat() == heard.concat() {
        return 0;
    }
    let mut prev: Vec<usize> = (0..=heard.len()).collect();
    for i in 1..=meant.len() {
        let mut cur = vec![i; heard.len() + 1];
        for j in 1..=heard.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(meant[i - 1] != heard[j - 1]));
        }
        prev = cur;
    }
    prev[heard.len()].min(meant.len())
}

fn hear(session: &mut Session, samples: &[f32]) -> String {
    let options = RunOptions { language: Some("en".into()), timestamps: TimestampKind::None, ..Default::default() };
    session.run(samples, &options).unwrap_or_else(|e| panic!("run: {e}")).text.trim().to_string()
}

fn write_wav(path: &std::path::Path, samples: &[f32], rate: u32) {
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    let len = samples.len() as u32 * 2;
    bytes.extend(b"RIFF");
    bytes.extend((36 + len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend(len.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    std::fs::write(path, bytes).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [binary, dir, model, list, options @ ..] = args.as_slice() else {
        eprintln!("usage: voice_roundtrip <voice worker> <phonon dir> <parakeet.gguf> <list.tsv> [--voices a,b] [--as-is] [--params json] [--out file] [--wav dir]");
        std::process::exit(2);
    };
    let value = |name: &str| options.iter().position(|o| o == name).and_then(|i| options.get(i + 1)).cloned();
    let voices = value("--voices").unwrap_or_else(|| "hadley".into());
    let as_is = options.iter().any(|o| o == "--as-is");
    let extra: Value = serde_json::from_str(&value("--params").unwrap_or_else(|| "{}".into())).expect("--params is JSON");
    let mut out = value("--out").map(|p| std::fs::File::create(p).unwrap());
    let wav = value("--wav").map(std::path::PathBuf::from);

    let text = std::fs::read_to_string(list).expect("the list");
    let items: Vec<(&str, &str)> = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).map(|l| l.split_once('\t').unwrap_or((l, l))).collect();
    let mut worker = Worker::start(binary, dir);
    let model = Model::load(std::path::Path::new(model)).unwrap_or_else(|e| panic!("load failed: {e}"));
    let mut session = model.session().unwrap_or_else(|e| panic!("session: {e}"));

    let (mut all_wrong, mut all_words) = (0, 0);
    for voice in voices.split(',') {
        let (mut wrong, mut count, mut clean, mut seconds) = (0, 0, 0, 0.0);
        for (n, (written, meant)) in items.iter().enumerate() {
            let text = if as_is { before(written) } else { spoken::say_for_model(written).text };
            let mut params = json!({ "text": text, "voice": voice });
            for (k, v) in extra.as_object().into_iter().flatten() {
                params[k] = v.clone();
            }
            let (_, audio) = worker.call("speak", params);
            seconds += audio.len() as f64 / worker.rate;
            if let Some(dir) = &wav {
                write_wav(&dir.join(format!("{voice}-{n:03}.wav")), &audio, worker.rate as u32);
            }
            let heard = hear(&mut session, &to_16k(&audio, worker.rate));
            let (a, b) = (words(meant), words(&heard));
            let e = errors(&a, &b);
            wrong += e;
            count += a.len();
            clean += usize::from(e == 0);
            if let Some(out) = out.as_mut() {
                writeln!(out, "{voice}\t{e}\t{written}\t{text}\t{meant}\t{heard}").unwrap();
            }
        }
        println!("{voice}: {:.1}% of words wrong ({wrong}/{count}), {clean} of {} lines clean, {seconds:.0} s of audio", 100.0 * wrong as f64 / count as f64, items.len());
        all_wrong += wrong;
        all_words += count;
    }
    println!("all: {:.1}% of words wrong ({all_wrong}/{all_words})", 100.0 * f64::from(all_wrong as u32) / f64::from(all_words as u32));
}
