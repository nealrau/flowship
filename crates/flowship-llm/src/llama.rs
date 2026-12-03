//! The model runtime: llama.cpp on Metal, through the `llama-cpp-2` bindings.
//! One model stays loaded; prompts are formatted with the chat template stored
//! in the model file, and decoding is greedy (with a grammar from the JSON
//! schema when one is given, so plans and shaped tasks always parse).
//!
//! Prompt cache (D86): one context stays alive between requests, together with
//! the tokens it holds, so a request reads only the part of its prompt that
//! differs from the last one. Every polish starts with the same instructions,
//! about 700 tokens that used to be read again for each dictation; now only
//! the dictation is read. The polish instructions are read once, right after
//! the model loads (`prime`), and the kept context stays theirs: a request with
//! other instructions (a voice edit, an Agent plan) gets a context of its own,
//! as before, so it never pushes them out. So does a request longer than the
//! kept context allows (CACHED_MAX tokens), and every request when
//! FLOWSHIP_LLM_NO_CACHE is set (for comparing the two).
//! FLOWSHIP_LLM_DEBUG prints how much of each prompt was reused to stderr.

use flowship_llm::{Generate, Generator, TaskError};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use std::num::NonZeroU32;
use std::time::Instant;

/// The longest context a request may take; dictation and plans need far less.
const MAX_CONTEXT: u32 = 16_384;
/// The kept context holds this many tokens at first and grows to CACHED_MAX
/// when a request needs more. Each token's keys and values take about 144 KB
/// with Qwen3 4B, so it keeps about 290 MB (590 MB when grown) while the worker
/// runs; FlowShip closes the worker after a quiet spell (D80).
const CACHED_MIN: u32 = 2_048;
const CACHED_MAX: u32 = 4_096;
/// Room for the answer's last tokens beyond what the request asks for.
const SPARE: u32 = 64;
/// A request shares the kept context's instructions when this much of its
/// start matches; the chat template alone shares only a few tokens.
const SAME_INSTRUCTIONS: usize = 32;

fn failed(what: &str, e: impl std::fmt::Display) -> TaskError {
    TaskError::new("model_failed", format!("{what}: {e}"))
}

pub struct Llama {
    backend: LlamaBackend,
    model: Option<Loaded>,
    /// Off with FLOWSHIP_LLM_NO_CACHE: every request reads its whole prompt.
    cache_on: bool,
    /// FLOWSHIP_LLM_DEBUG: how much of each prompt was reused, to stderr.
    debug: bool,
}

struct Loaded {
    /// The context kept between requests. Declared before `model`, because
    /// fields are dropped in order and the context borrows the model.
    cache: Option<Cache>,
    path: String,
    /// Boxed, so the model stays at one address while the context borrows it.
    model: Box<LlamaModel>,
    /// Hybrid models (Qwen3 1.7B, 8B) think unless an empty thought is given.
    hybrid: bool,
}

/// A context and the tokens it holds, from position 0.
struct Cache {
    ctx: LlamaContext<'static>,
    n_ctx: u32,
    held: Vec<LlamaToken>,
}

/// The loaded model, with a lifetime the kept context can hold.
///
/// # Safety
/// The reference must not be used after `loaded` is dropped or its model is
/// replaced. `Loaded` never moves the model out of its Box, and the kept
/// context, the only holder that outlives a call, is a field of the same
/// `Loaded` dropped before the model.
unsafe fn model_of(loaded: &Loaded) -> &'static LlamaModel {
    // SAFETY: see above; the Box's heap address does not change while `loaded` lives.
    unsafe { &*std::ptr::from_ref::<LlamaModel>(&loaded.model) }
}

impl Llama {
    pub fn new() -> Result<Llama, TaskError> {
        // llama.cpp's own logging goes to tracing, which nothing here listens to.
        llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default().with_logs_enabled(false));
        let backend = LlamaBackend::init().map_err(|e| failed("Starting llama.cpp failed", e))?;
        Ok(Llama {
            backend,
            model: None,
            cache_on: std::env::var_os("FLOWSHIP_LLM_NO_CACHE").is_none(),
            debug: std::env::var_os("FLOWSHIP_LLM_DEBUG").is_some(),
        })
    }

    /// Loads the model at `path` (every layer on the GPU), unless it is loaded already.
    pub fn load(&mut self, path: &str) -> Result<u128, TaskError> {
        if self.model.as_ref().is_some_and(|m| m.path == path) {
            return Ok(0);
        }
        if !std::path::Path::new(path).is_file() {
            return Err(TaskError::new("model_missing", format!("There is no model file at {path}.")));
        }
        self.model = None;
        let started = Instant::now();
        let params = LlamaModelParams::default().with_n_gpu_layers(1_000);
        let model = Box::new(LlamaModel::load_from_file(&self.backend, path, &params).map_err(|e| failed("Loading the model failed", e))?);
        let hybrid = model.chat_template(None).ok().and_then(|t| t.to_string().ok()).is_some_and(|t| t.contains("<think>") && t.contains("enable_thinking"));
        self.model = Some(Loaded { cache: None, path: path.to_string(), model, hybrid });
        Ok(started.elapsed().as_millis())
    }

    pub fn loaded(&self) -> Option<&str> {
        self.model.as_ref().map(|m| m.path.as_str())
    }

    /// Reads instructions into the kept context ahead of time, so the next
    /// request with them reads only its own text. Returns the milliseconds it took.
    pub fn prime(&mut self, system: &str) -> Result<u128, TaskError> {
        let started = Instant::now();
        let Some(loaded) = self.model.as_mut() else { return Ok(0) };
        if !self.cache_on {
            return Ok(0);
        }
        let tokens = prompt_tokens(loaded, system, "", false)?;
        let wanted = u32::try_from(tokens.len()).unwrap_or(u32::MAX).saturating_add(SPARE);
        if let Some(cache) = kept(&self.backend, loaded, wanted)? {
            read_prompt(&mut cache.ctx, &mut cache.held, cache.n_ctx, &tokens, self.debug)?;
            warm_step(&mut cache.ctx, &mut cache.held)?;
        }
        Ok(started.elapsed().as_millis())
    }
}

/// The prompt's tokens: the chat template with the instructions and the
/// request, and, for an answer from a hybrid model, an empty thought.
fn prompt_tokens(loaded: &Loaded, system: &str, user: &str, answer: bool) -> Result<Vec<LlamaToken>, TaskError> {
    let model = &*loaded.model;
    let template = model.chat_template(None).map_err(|e| failed("The model has no chat template", e))?;
    let messages = [
        LlamaChatMessage::new("system".into(), system.to_string()).map_err(|e| failed("Bad instructions", e))?,
        LlamaChatMessage::new("user".into(), user.to_string()).map_err(|e| failed("Bad request", e))?,
    ];
    let mut prompt = model.apply_chat_template(&template, &messages, true).map_err(|e| failed("Formatting the prompt failed", e))?;
    if answer && loaded.hybrid {
        // The same as enable_thinking=false: answer straight away.
        prompt.push_str("<think>\n\n</think>\n\n");
    }
    let vocab = model.vocab();
    let tokens = vocab.tokenize(prompt.as_bytes(), vocab.should_add_bos(), true);
    if tokens.is_empty() {
        return Err(TaskError::new("invalid_params", "The prompt is empty."));
    }
    Ok(tokens)
}

/// The kept context, made (or made larger) for a request of `wanted` tokens;
/// None when the request is too long to keep.
fn kept<'l>(backend: &LlamaBackend, loaded: &'l mut Loaded, wanted: u32) -> Result<Option<&'l mut Cache>, TaskError> {
    if wanted > CACHED_MAX {
        return Ok(None);
    }
    if loaded.cache.as_ref().is_none_or(|c| c.n_ctx < wanted) {
        let n_ctx = if wanted <= CACHED_MIN { CACHED_MIN } else { CACHED_MAX };
        // The old context goes first, so its memory is back before the new one is made.
        loaded.cache = None;
        // SAFETY: the context is stored in `loaded.cache`, which is dropped before the model.
        let model = unsafe { model_of(loaded) };
        let params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(n_ctx)).with_n_batch(n_ctx);
        let ctx = model.new_context(backend, params).map_err(|e| failed("Making a context failed", e))?;
        loaded.cache = Some(Cache { ctx, n_ctx, held: Vec::new() });
    }
    Ok(loaded.cache.as_mut())
}

/// The length of the shared start of what the context holds and the prompt,
/// leaving at least the prompt's last token to read (its logits pick the first
/// answer token).
fn reusable(held: &[LlamaToken], prompt: &[LlamaToken]) -> usize {
    held.iter().zip(prompt).take_while(|(a, b)| a == b).count().min(prompt.len().saturating_sub(1))
}

/// Reads the part of `prompt` the context does not hold yet, after dropping
/// whatever it holds past the shared start. Returns the batch whose last
/// token's logits pick the first answer token. On a failure the context is
/// emptied, so what it holds and `held` never disagree.
fn read_prompt(ctx: &mut LlamaContext<'_>, held: &mut Vec<LlamaToken>, n_ctx: u32, prompt: &[LlamaToken], debug: bool) -> Result<LlamaBatch<'static>, TaskError> {
    let mut keep = reusable(held, prompt);
    if keep < held.len() && ctx.kv_cache_seq_rm(0, u32::try_from(keep).ok(), None).is_err() {
        // This model cannot drop part of what it holds: start over.
        ctx.clear_kv_cache();
        keep = 0;
    }
    if debug {
        eprintln!("flowship-llm: prompt {} tokens, {keep} reused, context {n_ctx}", prompt.len());
    }
    held.truncate(keep);
    let mut batch = LlamaBatch::new(n_ctx as usize, 1);
    let last = prompt.len() - 1;
    let read = (|| {
        for (i, token) in prompt.iter().enumerate().skip(keep) {
            batch.add(*token, i32::try_from(i).unwrap_or(i32::MAX), &[0], i == last).map_err(|e| failed("Reading the prompt failed", e))?;
        }
        ctx.decode(&mut batch).map_err(|e| failed("Reading the prompt failed", e))
    })();
    if let Err(e) = read {
        ctx.clear_kv_cache();
        held.clear();
        return Err(e);
    }
    held.extend_from_slice(&prompt[keep..]);
    Ok(batch)
}

/// One step of writing an answer, then thrown away, so the first real answer
/// does not wait for the GPU to set up writing one token at a time.
fn warm_step(ctx: &mut LlamaContext<'_>, held: &mut Vec<LlamaToken>) -> Result<(), TaskError> {
    let Some(&last) = held.last() else { return Ok(()) };
    let at = held.len();
    let mut batch = LlamaBatch::new(1, 1);
    let stepped = batch.add(last, i32::try_from(at).unwrap_or(i32::MAX), &[0], true).map_err(|e| failed("Warming up failed", e)).and_then(|()| ctx.decode(&mut batch).map_err(|e| failed("Warming up failed", e)));
    if stepped.is_err() || ctx.kv_cache_seq_rm(0, u32::try_from(at).ok(), None).is_err() {
        ctx.clear_kv_cache();
        held.clear();
    }
    stepped
}

/// Writes the answer after the prompt, one greedy token at a time; every
/// token it writes stays in the context and in `held`.
fn answer(ctx: &mut LlamaContext<'_>, held: &mut Vec<LlamaToken>, mut batch: LlamaBatch<'static>, model: &LlamaModel, request: &Generate) -> Result<String, TaskError> {
    let vocab = model.vocab();
    let mut sampler = match &request.json_schema {
        Some(schema) => {
            let grammar = llama_cpp_2::json_schema_to_grammar(&schema.to_string()).map_err(|e| failed("The answer's format could not be set", e))?;
            let grammar = LlamaSampler::grammar(model, &grammar, "root").map_err(|e| failed("The answer's format could not be set", e))?;
            LlamaSampler::chain_simple([grammar, LlamaSampler::greedy()])
        }
        None => LlamaSampler::greedy(),
    };
    let mut out: Vec<u8> = Vec::new();
    for _ in 0..request.max_tokens {
        let token = sampler.sample(ctx, batch.n_tokens() - 1);
        if vocab.is_eog(token) {
            break;
        }
        out.extend(vocab.token_to_piece(token, false, None));
        batch.clear();
        let position = i32::try_from(held.len()).unwrap_or(i32::MAX);
        let wrote = batch.add(token, position, &[0], true).map_err(|e| failed("Writing the answer failed", e)).and_then(|()| ctx.decode(&mut batch).map_err(|e| failed("Writing the answer failed", e)));
        if let Err(e) = wrote {
            ctx.clear_kv_cache();
            held.clear();
            return Err(e);
        }
        held.push(token);
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

impl Generator for Llama {
    fn generate(&mut self, request: &Generate) -> Result<String, TaskError> {
        let loaded = self.model.as_mut().ok_or_else(|| TaskError::new("not_loaded", "No model is loaded."))?;
        let tokens = prompt_tokens(loaded, &request.system, &request.user, true)?;
        let wanted = u32::try_from(tokens.len()).unwrap_or(u32::MAX).saturating_add(request.max_tokens).saturating_add(SPARE);
        if wanted > MAX_CONTEXT {
            return Err(TaskError::new("too_long", "The text is too long for the on-device model."));
        }
        // SAFETY: used only during this call, while `self.model` holds `loaded`.
        let model = unsafe { model_of(loaded) };
        // The kept context is for requests with its instructions (or the first request, if nothing was read ahead).
        let ours = loaded.cache.as_ref().is_none_or(|c| c.held.is_empty() || reusable(&c.held, &tokens) >= SAME_INSTRUCTIONS);
        if self.cache_on
            && ours
            && let Some(cache) = kept(&self.backend, loaded, wanted)?
        {
            let batch = read_prompt(&mut cache.ctx, &mut cache.held, cache.n_ctx, &tokens, self.debug)?;
            return answer(&mut cache.ctx, &mut cache.held, batch, model, request);
        }
        // Other instructions, or too long to keep: a context of its own, sized to the request.
        let n_ctx = wanted.max(1_024);
        let params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(n_ctx)).with_n_batch(n_ctx);
        let mut ctx = model.new_context(&self.backend, params).map_err(|e| failed("Making a context failed", e))?;
        let mut held = Vec::new();
        let batch = read_prompt(&mut ctx, &mut held, n_ctx, &tokens, self.debug)?;
        answer(&mut ctx, &mut held, batch, model, request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(ids: &[i32]) -> Vec<LlamaToken> {
        ids.iter().map(|&i| LlamaToken(i)).collect()
    }

    #[test]
    fn a_request_reuses_the_shared_start_and_reads_its_last_token_again() {
        // The same instructions, a different dictation: everything before the dictation is reused.
        assert_eq!(reusable(&t(&[1, 2, 3, 4, 9, 9]), &t(&[1, 2, 3, 4, 5, 6])), 4);
        // Nothing in common, or an empty context: everything is read.
        assert_eq!(reusable(&t(&[7, 8]), &t(&[1, 2, 3])), 0);
        assert_eq!(reusable(&[], &t(&[1, 2, 3])), 0);
        // The very same prompt again: its last token is read again, for the first answer token.
        assert_eq!(reusable(&t(&[1, 2, 3]), &t(&[1, 2, 3])), 2);
        // A longer context than the prompt (the last answer is held too).
        assert_eq!(reusable(&t(&[1, 2, 3, 4, 5, 6, 7]), &t(&[1, 2, 3])), 2);
    }
}
