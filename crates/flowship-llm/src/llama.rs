//! The model runtime: llama.cpp on Metal, through the `llama-cpp-2` bindings.
//! One model stays loaded; each request gets a fresh context sized to it, its
//! prompt formatted with the chat template stored in the model file, and
//! greedy decoding (with a grammar from the JSON schema when one is given, so
//! plans and shaped tasks always parse).

use flowship_llm::{Generate, Generator, TaskError};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::time::Instant;

/// The longest context a request may take; dictation and plans need far less.
const MAX_CONTEXT: u32 = 16_384;

fn failed(what: &str, e: impl std::fmt::Display) -> TaskError {
    TaskError::new("model_failed", format!("{what}: {e}"))
}

pub struct Llama {
    backend: LlamaBackend,
    model: Option<Loaded>,
}

struct Loaded {
    path: String,
    model: LlamaModel,
    /// Hybrid models (Qwen3 1.7B, 8B) think unless an empty thought is given.
    hybrid: bool,
}

impl Llama {
    pub fn new() -> Result<Llama, TaskError> {
        // llama.cpp's own logging goes to tracing, which nothing here listens to.
        llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default().with_logs_enabled(false));
        let backend = LlamaBackend::init().map_err(|e| failed("Starting llama.cpp failed", e))?;
        Ok(Llama { backend, model: None })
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
        let model = LlamaModel::load_from_file(&self.backend, path, &params).map_err(|e| failed("Loading the model failed", e))?;
        let hybrid = model.chat_template(None).ok().and_then(|t| t.to_string().ok()).is_some_and(|t| t.contains("<think>") && t.contains("enable_thinking"));
        self.model = Some(Loaded { path: path.to_string(), model, hybrid });
        Ok(started.elapsed().as_millis())
    }

    pub fn loaded(&self) -> Option<&str> {
        self.model.as_ref().map(|m| m.path.as_str())
    }
}

impl Generator for Llama {
    fn generate(&mut self, request: &Generate) -> Result<String, TaskError> {
        let loaded = self.model.as_ref().ok_or_else(|| TaskError::new("not_loaded", "No model is loaded."))?;
        let model = &loaded.model;
        let template = model.chat_template(None).map_err(|e| failed("The model has no chat template", e))?;
        let messages = [
            LlamaChatMessage::new("system".into(), request.system.clone()).map_err(|e| failed("Bad instructions", e))?,
            LlamaChatMessage::new("user".into(), request.user.clone()).map_err(|e| failed("Bad request", e))?,
        ];
        let mut prompt = model.apply_chat_template(&template, &messages, true).map_err(|e| failed("Formatting the prompt failed", e))?;
        if loaded.hybrid {
            // The same as enable_thinking=false: answer straight away.
            prompt.push_str("<think>\n\n</think>\n\n");
        }
        let vocab = model.vocab();
        let tokens = vocab.tokenize(prompt.as_bytes(), vocab.should_add_bos(), true);
        if tokens.is_empty() {
            return Err(TaskError::new("invalid_params", "The prompt is empty."));
        }
        let wanted = u32::try_from(tokens.len()).unwrap_or(u32::MAX).saturating_add(request.max_tokens).saturating_add(64);
        if wanted > MAX_CONTEXT {
            return Err(TaskError::new("too_long", "The text is too long for the on-device model."));
        }
        let n_ctx = wanted.max(1_024);
        let params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(n_ctx)).with_n_batch(n_ctx);
        let mut ctx = model.new_context(&self.backend, params).map_err(|e| failed("Making a context failed", e))?;

        let mut batch = LlamaBatch::new(n_ctx as usize, 1);
        let last = tokens.len() - 1;
        for (i, token) in tokens.iter().enumerate() {
            batch.add(*token, i32::try_from(i).unwrap_or(i32::MAX), &[0], i == last).map_err(|e| failed("Reading the prompt failed", e))?;
        }
        ctx.decode(&mut batch).map_err(|e| failed("Reading the prompt failed", e))?;

        let mut sampler = match &request.json_schema {
            Some(schema) => {
                let grammar = llama_cpp_2::json_schema_to_grammar(&schema.to_string()).map_err(|e| failed("The answer's format could not be set", e))?;
                let grammar = LlamaSampler::grammar(model, &grammar, "root").map_err(|e| failed("The answer's format could not be set", e))?;
                LlamaSampler::chain_simple([grammar, LlamaSampler::greedy()])
            }
            None => LlamaSampler::greedy(),
        };
        let mut out: Vec<u8> = Vec::new();
        let mut position = i32::try_from(tokens.len()).unwrap_or(i32::MAX);
        for _ in 0..request.max_tokens {
            let token = sampler.sample(&ctx, batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                break;
            }
            out.extend(vocab.token_to_piece(token, false, None));
            batch.clear();
            batch.add(token, position, &[0], true).map_err(|e| failed("Writing the answer failed", e))?;
            position += 1;
            ctx.decode(&mut batch).map_err(|e| failed("Writing the answer failed", e))?;
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}
