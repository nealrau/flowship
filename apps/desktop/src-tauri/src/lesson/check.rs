//! `flowship --lesson-check <folder> [strong|fast] [requests...]`: writes real
//! lessons with the saved key and times every line. No window, no voice, no
//! Dock icon, and the running FlowShip is not touched. Each lesson is saved as
//! JSON (its ops with the milliseconds they came at), so the board can play it
//! in a browser preview (`/lesson?script=`).

use super::script::{Out, Script};
use super::{Teacher, prompt};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const FLAG: &str = "--lesson-check";
const REQUESTS: [&str; 3] = ["Teach me what polyatomic ions are.", "Teach me the Pythagorean theorem and draw it.", "Teach me how a solar eclipse happens and show me."];

#[derive(Default)]
struct Heard {
    script: Script,
    first_words: Option<u128>,
    first_visual: Option<u128>,
    first_model: Option<u128>,
    ops: Vec<(u128, Value)>,
}

pub fn from_args(args: &[String]) -> Option<i32> {
    let at = args.iter().position(|a| a == FLAG)?;
    let Some(folder) = args.get(at + 1).map(std::path::PathBuf::from).filter(|p| p.is_dir()) else {
        println!("usage: flowship {FLAG} <folder> [fast|strong] [requests...]");
        return Some(2);
    };
    // Lessons are written by the strong model; "fast" is for comparing.
    let strong = args.get(at + 2).is_none_or(|a| a != "fast");
    let skip = at + 2 + usize::from(args.get(at + 2).is_some_and(|a| a == "strong" || a == "fast"));
    let said: Vec<String> = args.iter().skip(skip).cloned().collect();
    let requests = if said.is_empty() { REQUESTS.iter().map(ToString::to_string).collect() } else { said };
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => {
            println!("Could not start: {e}");
            return Some(2);
        }
    };
    Some(match runtime.block_on(run(&folder, strong, &requests)) {
        Ok(()) => 0,
        Err(e) => {
            println!("{e}");
            1
        }
    })
}

async fn run(folder: &std::path::Path, strong: bool, requests: &[String]) -> Result<(), String> {
    let db = crate::db::Db::open(&crate::paths::Paths::detect().database()).map_err(|e| format!("FlowShip's database could not be opened: {e}"))?;
    let mut choice = crate::code::choose(&db.keys_list().unwrap_or_default())?;
    if let Some(fast) = crate::code::anthropic::default_fast(&choice.model).filter(|_| !strong && choice.provider == "anthropic") {
        choice.model = fast.to_string();
    }
    let key = crate::keys::load_secret(&choice.provider)?.ok_or("The saved key is missing from the keychain.")?;
    let http = crate::code::provider_client()?;
    crate::agent::task::warm(&http, &choice.base_url).await;
    println!("model: {}", choice.model);
    println!("{:<52} {:>11} {:>12} {:>9} {:>8} {:>5} {:>8}", "ms after the request", "first words", "first visual", "first 3D", "whole", "ops", "dropped");
    for (i, request) in requests.iter().enumerate() {
        let topic = flowship_core::lesson::topic(request).unwrap_or_else(|| request.clone());
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let began = Instant::now();
        let sink = heard.clone();
        let raw: crate::code::anthropic::PartialSink = Arc::new(move |text: &str| {
            let mut h = sink.lock().unwrap_or_else(|p| p.into_inner());
            let at = began.elapsed().as_millis();
            for out in h.script.push(text) {
                match out {
                    Out::Partial(_) => h.first_words = h.first_words.or(Some(at)),
                    Out::Op(op) => {
                        match op["op"].as_str().unwrap_or_default() {
                            "say" => h.first_words = h.first_words.or(Some(at)),
                            "title" | "next" | "ask" => {}
                            name => {
                                h.first_visual = h.first_visual.or(Some(at));
                                if name == "model" {
                                    h.first_model = h.first_model.or(Some(at));
                                }
                            }
                        }
                        h.ops.push((at, op));
                    }
                }
            }
        });
        let mut teacher = Teacher::open(http.clone(), key.clone(), &choice, &prompt::first(&topic), raw);
        let turn = teacher.next().await?;
        let whole = began.elapsed().as_millis();
        let h = heard.lock().unwrap_or_else(|p| p.into_inner());
        let show = |v: Option<u128>| v.map_or("none".to_string(), |n| n.to_string());
        println!("{request:<52} {:>11} {:>12} {:>9} {whole:>8} {:>5} {:>8}", show(h.first_words), show(h.first_visual), show(h.first_model), h.ops.len(), h.script.dropped);
        println!("  {} tokens in ({} cached), {} out", turn.usage.input_tokens, turn.usage.cache_read_tokens, turn.usage.output_tokens);
        let saved = json!({ "topic": topic, "title": flowship_core::lesson::title(&topic), "ops": h.ops.iter().map(|(at, op)| json!({ "at": at, "op": op })).collect::<Vec<_>>() });
        let file = folder.join(format!("lesson-{}-{}.json", if strong { "strong" } else { "fast" }, i + 1));
        std::fs::write(&file, serde_json::to_vec_pretty(&saved).unwrap_or_default()).map_err(|e| format!("Could not save {}: {e}", file.display()))?;
    }
    Ok(())
}
