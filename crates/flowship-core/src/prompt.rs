//! Prompt Mode: what a dictated request is, which agent it is for, and how
//! that agent's maker says a prompt for it should be shaped.
//!
//! The kind of request (a coding task, a question, something to write, a
//! research ask, an analysis) comes from the words; the agent (Claude, Claude
//! Code, ChatGPT, Codex, Cursor, Gemini, Copilot, Perplexity and the others in
//! `smart::AI_CHAT_*`) comes from the app, the window title and the page
//! address. `guide` gives the on-device model the shaping rules for that pair;
//! `shape` is the deterministic layout used when the model cannot run.
//!
//! Every rule keeps the speaker's own words: FlowShip only orders, labels and
//! cleans what was said. It never adds a request, a file, a check or a fact,
//! because the person sends the prompt as their own.
//!
//! Sources, read 2026-12-06 (docs/prompt-mode.md says which rule came from where):
//! - Anthropic, Prompting best practices:
//!   https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices
//!   (be explicit about the action, give the reason behind a rule, XML tags to
//!   separate parts, say what to do rather than what not to do).
//! - Anthropic, Best practices for Claude Code: https://code.claude.com/docs/en/best-practices
//!   (name the file, the symptom and what fixed means; give a pass or fail check).
//! - OpenAI, Prompt engineering: https://developers.openai.com/api/docs/guides/prompt-engineering
//!   (Markdown labels and lists for sections, precise and explicit instructions).
//! - OpenAI, GPT-5 prompting guide: https://developers.openai.com/cookbook/examples/gpt-5/gpt-5_prompting_guide
//!   (no contradictory or vague instructions; state the format and length).
//! - OpenAI, Reasoning best practices: https://developers.openai.com/api/docs/guides/reasoning-best-practices
//!   (simple and direct, a concrete success criterion, no "think step by step").
//! - OpenAI, Codex prompting: https://developers.openai.com/codex/prompting
//!   (goal, context, output and boundaries; describe the result, not the steps;
//!   numbered reproduction steps; say how to verify).
//! - Cursor, Best practices for coding with agents: https://cursor.com/blog/agent-best-practices
//!   (specific prompts, verifiable goals such as tests and types).
//! - Google, Prompt design strategies: https://ai.google.dev/gemini-api/docs/prompting-strategies
//!   (constraints and format stated; long context first, the question last).
//! - Microsoft, Copilot prompts: https://support.microsoft.com/en-us/topic/learn-about-copilot-prompts-f6c3b467-f07c-4db1-ae54-ffac96184dd5
//!   (goal, context, source, expectations).
//! - Perplexity, Prompt guide: https://docs.perplexity.ai/guides/prompt-guide
//!   (a specific, searchable question; cap list lengths; no few-shot examples).
//! - Mistral, Prompting: https://docs.mistral.ai/guides/prompting_capabilities/
//!   (objective measures instead of vague words, sections).
//! - DeepSeek-R1, Usage recommendations: https://github.com/deepseek-ai/DeepSeek-R1
//!   (every instruction in the user's own message).
//!
//! xAI publishes no prompting guide that could be read (its page answered 404),
//! so Grok gets the general rules.

use crate::task;

/// What the person is asking for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptKind {
    /// Write, change, fix or explain code.
    Code,
    /// A question to answer.
    Question,
    /// Something to write or edit: an email, a post, an essay.
    Writing,
    /// Find out what sources say.
    Research,
    /// Compare, evaluate or make sense of material.
    Analysis,
    /// Anything else.
    #[default]
    General,
}

impl PromptKind {
    pub fn id(self) -> &'static str {
        match self {
            PromptKind::Code => "code",
            PromptKind::Question => "question",
            PromptKind::Writing => "writing",
            PromptKind::Research => "research",
            PromptKind::Analysis => "analysis",
            PromptKind::General => "general",
        }
    }

    /// How the model shapes this kind of request (see the sources above).
    fn rules(self) -> &'static [&'static str] {
        match self {
            // Anthropic: be explicit about the action; Claude Code and Codex: name the files, the symptom,
            // numbered reproduction steps, and the check that says it is done.
            PromptKind::Code => &[
                "Start with the change or fix the speaker wants, as a direct instruction in their words.",
                "Then, only as the speaker gave them: where (files, functions, error messages), steps to reproduce as a numbered list, limits on the change, and how to check it is done (a test, a command, a result).",
                "Keep file names, symbols, commands and error text exactly as said, in backticks.",
            ],
            // OpenAI and Anthropic: ask directly, state the answer's shape.
            PromptKind::Question => {
                &["Ask the question first, directly, and keep it a question.", "Add only the background and the shape of the answer (length, format, level of detail) the speaker gave."]
            }
            // Anthropic and Gemini: purpose, audience and format stated; the text to work on in its own block.
            PromptKind::Writing => {
                &["Start with what to write or edit.", "Then the audience, purpose, tone, length and format the speaker gave.", "Text the speaker wants rewritten goes last, in its own block."]
            }
            // Perplexity: a specific, searchable question, with list sizes and scope stated.
            PromptKind::Research => &[
                "Start with the research question, specific enough to search, with names and terms exactly as said.",
                "Then the scope the speaker gave: dates, places, sources to use or avoid, how many results, and the format.",
            ],
            // OpenAI reasoning guide: a concrete success criterion; Mistral: objective measures.
            PromptKind::Analysis => {
                &["Start with what to analyze and the question the analysis must answer.", "Then the material, the criteria to judge by, and the format of the result the speaker gave."]
            }
            PromptKind::General => &["Start with the request, then any background, then the requirements as a short list."],
        }
    }
}

/// The assistant the prompt is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Agent {
    Claude,
    ClaudeCode,
    ChatGpt,
    Codex,
    Cursor,
    Gemini,
    Copilot,
    Perplexity,
    DeepSeek,
    Grok,
    Mistral,
    /// An AI chat FlowShip has no vendor guidance for (Poe, Meta AI, Hugging Face, T3 Chat).
    #[default]
    Other,
}

/// How a prompt is laid out for an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// The request, then "Context:" and "Requirements:" (OpenAI: Markdown labels and lists).
    Plain,
    /// Each part in XML tags (Anthropic: tags separate instructions, context and requirements).
    Xml,
    /// "Goal:", "Context:", "Constraints:", "Done when:" (Codex: goal, context, boundaries, done).
    Goal,
    /// Background first, the request last (Gemini: the question after the context).
    ContextFirst,
    /// "Goal:", "Context:", "Source:", "Expectations:" (Microsoft's Copilot frame).
    Copilot,
}

impl Agent {
    pub fn id(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::ClaudeCode => "claude-code",
            Agent::ChatGpt => "chatgpt",
            Agent::Codex => "codex",
            Agent::Cursor => "cursor",
            Agent::Gemini => "gemini",
            Agent::Copilot => "copilot",
            Agent::Perplexity => "perplexity",
            Agent::DeepSeek => "deepseek",
            Agent::Grok => "grok",
            Agent::Mistral => "mistral",
            Agent::Other => "other",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::ClaudeCode => "Claude Code",
            Agent::ChatGpt => "ChatGPT",
            Agent::Codex => "Codex",
            Agent::Cursor => "Cursor",
            Agent::Gemini => "Gemini",
            Agent::Copilot => "Microsoft Copilot",
            Agent::Perplexity => "Perplexity",
            Agent::DeepSeek => "DeepSeek",
            Agent::Grok => "Grok",
            Agent::Mistral => "Le Chat by Mistral",
            Agent::Other => "an AI assistant",
        }
    }

    /// Agents that work in a codebase: a request with no other kind is a coding task.
    pub fn codes(self) -> bool {
        matches!(self, Agent::ClaudeCode | Agent::Codex | Agent::Cursor)
    }

    fn layout(self) -> Layout {
        match self {
            Agent::Claude | Agent::ClaudeCode => Layout::Xml,
            Agent::Codex | Agent::Cursor => Layout::Goal,
            Agent::Gemini => Layout::ContextFirst,
            Agent::Copilot => Layout::Copilot,
            Agent::ChatGpt | Agent::Perplexity | Agent::DeepSeek | Agent::Grok | Agent::Mistral | Agent::Other => Layout::Plain,
        }
    }

    /// What this agent's maker adds to the general rules (see the sources above).
    fn rules(self) -> &'static [&'static str] {
        match self {
            // Anthropic: XML tags; the reason behind an instruction helps Claude follow it.
            Agent::Claude => &["Put each part in XML tags named for what it holds.", "Keep any reason the speaker gave next to the requirement it explains."],
            Agent::ClaudeCode => &[
                "Put each part in XML tags named for what it holds.",
                "Keep any reason the speaker gave next to the requirement it explains.",
                "Claude Code reads the repository itself: keep the specific files, symptoms and checks the speaker named.",
            ],
            // OpenAI: precise, explicit, no contradictions; Markdown labels and dash lists.
            Agent::ChatGpt => &["Use short labels and dash lists.", "Make every requirement precise and keep them consistent: when the speaker changed their mind, keep only the final version."],
            // Codex prompting: describe the result, not the steps; keep the task scoped.
            Agent::Codex => &["Describe the result wanted, not a list of steps, unless the speaker gave steps.", "Keep the scope the speaker gave and nothing wider."],
            // Cursor: specific prompts and verifiable goals.
            Agent::Cursor => &["Keep every specific the speaker named (files, edge cases, patterns to follow) and any test, type or lint check they gave."],
            // Gemini: constraints and format explicit; the question at the end, after the context.
            Agent::Gemini => &["Put the background first and the request or question last.", "State the constraints and the format the speaker gave plainly."],
            // Microsoft: goal, context, source, expectations; only the goal is needed.
            Agent::Copilot => &["Use the labels Goal, Context, Source and Expectations. Source is where the answer should come from (a file, a page, emails), only when the speaker named one."],
            // Perplexity: specific search terms, capped list lengths, no examples.
            Agent::Perplexity => &["Keep it one specific, searchable question or request, with the speaker's limits (how many, which dates, which sources) after it.", "Add no examples."],
            // DeepSeek-R1: every instruction in the one user message.
            Agent::DeepSeek => &["Keep every instruction in this one message, in plain words."],
            // Mistral: objective measures, sections.
            Agent::Mistral => &["Use short labels and dash lists.", "Keep every measure the speaker gave (a word count, a number of items) exact."],
            Agent::Grok | Agent::Other => &["Use short labels and dash lists."],
        }
    }
}

/// Which agent a target app, window and page is, as far as FlowShip can tell.
/// `app_id` is a macOS bundle id or a Windows executable name.
pub fn agent_for(app_id: &str, title: &str, url: Option<&str>) -> Agent {
    let id = app_id.to_ascii_lowercase();
    let title = title.to_ascii_lowercase();
    let app = |names: &[&str]| names.iter().any(|n| id == *n || (n.ends_with(".exe") && id.ends_with(n)));
    // A terminal or the Claude app whose window names Claude Code is Claude Code.
    if title.contains("claude code") {
        return Agent::ClaudeCode;
    }
    if app(&["com.openai.codex", "codex.exe"]) {
        return Agent::Codex;
    }
    if app(&["com.anthropic.claudefordesktop", "claude.exe"]) {
        return Agent::Claude;
    }
    if app(&["com.openai.chat", "chatgpt.exe"]) {
        return Agent::ChatGpt;
    }
    if app(&["com.todesktop.230313mzl4w4u92", "cursor.exe"]) {
        return Agent::Cursor;
    }
    if app(&["com.google.gemini"]) {
        return Agent::Gemini;
    }
    if app(&["com.microsoft.copilot", "copilot.exe"]) {
        return Agent::Copilot;
    }
    if app(&["ai.perplexity.mac", "perplexity.exe"]) {
        return Agent::Perplexity;
    }
    if let Some(agent) = url.and_then(agent_for_url) {
        return agent;
    }
    // A browser without an address: the site's name in the tab title ("Fix login - Claude").
    let t = title.trim_end_matches(" - safari").trim_end_matches(" - google chrome").trim_end_matches(" - brave").trim_end_matches(" - microsoft edge").trim();
    let tail = t.rsplit([' ', '|', '-']).find(|w| !w.is_empty()).unwrap_or("");
    let named = |k: &str| t == k || tail == k;
    if named("codex") {
        Agent::Codex
    } else if t.contains("chatgpt") {
        Agent::ChatGpt
    } else if named("claude") {
        Agent::Claude
    } else if named("gemini") {
        Agent::Gemini
    } else if named("perplexity") {
        Agent::Perplexity
    } else if named("copilot") {
        Agent::Copilot
    } else if named("deepseek") {
        Agent::DeepSeek
    } else if named("grok") {
        Agent::Grok
    } else if t.ends_with("le chat") || t.contains("mistral") {
        Agent::Mistral
    } else {
        Agent::Other
    }
}

fn agent_for_url(url: &str) -> Option<Agent> {
    let u = url.to_ascii_lowercase();
    let u = u.split("://").nth(1).unwrap_or(&u);
    let u = u.strip_prefix("www.").unwrap_or(u);
    let at = |prefix: &str| u.starts_with(prefix);
    // The longer address first: claude.ai/code is Claude Code, chatgpt.com/codex is Codex.
    let agent = if at("claude.ai/code") {
        Agent::ClaudeCode
    } else if at("claude.ai") {
        Agent::Claude
    } else if at("chatgpt.com/codex") {
        Agent::Codex
    } else if at("chatgpt.com") || at("chat.openai.com") {
        Agent::ChatGpt
    } else if at("cursor.com/agents") {
        Agent::Cursor
    } else if at("gemini.google.com") || at("aistudio.google.com") {
        Agent::Gemini
    } else if at("copilot.microsoft.com") {
        Agent::Copilot
    } else if at("perplexity.ai") {
        Agent::Perplexity
    } else if at("chat.deepseek.com") {
        Agent::DeepSeek
    } else if at("grok.com") {
        Agent::Grok
    } else if at("chat.mistral.ai") {
        Agent::Mistral
    } else {
        return None;
    };
    Some(agent)
}

/* ---------------------------------------------------------- the kind */

/// Words and phrases that point to a kind, matched as whole words.
const CODE_WORDS: &[&str] = &[
    "code",
    "codebase",
    "function",
    "method",
    "class",
    "bug",
    "error",
    "exception",
    "stack trace",
    "crash",
    "crashes",
    "compile",
    "compiler",
    "unit test",
    "tests",
    "refactor",
    "repo",
    "repository",
    "commit",
    "branch",
    "pull request",
    "api",
    "endpoint",
    "database",
    "schema",
    "sql",
    "script",
    "component",
    "deploy",
    "lint",
    "typescript",
    "javascript",
    "python",
    "rust",
    "swift",
    "kotlin",
    "java",
    "css",
    "html",
    "react",
    "regex",
    "variable",
    "npm",
    "pnpm",
    "cargo",
    "git",
    "docker",
    "frontend",
    "backend",
    "debug",
    "implement",
    "type error",
    "null pointer",
];
const WRITING_WORDS: &[&str] = &[
    "write",
    "draft",
    "rewrite",
    "rephrase",
    "proofread",
    "edit",
    "email",
    "letter",
    "essay",
    "blog",
    "post",
    "tweet",
    "caption",
    "cover letter",
    "announcement",
    "bio",
    "speech",
    "story",
    "poem",
    "headline",
    "newsletter",
    "reply",
    "toast",
    "slogan",
    "tagline",
    "paragraph",
];
const RESEARCH_WORDS: &[&str] = &[
    "research",
    "sources",
    "cite",
    "citations",
    "studies",
    "study",
    "papers",
    "latest",
    "recent",
    "news",
    "look up",
    "find out",
    "search",
    "statistics",
    "evidence",
    "history of",
    "what does the science",
    "reviews",
    "find me",
];
const ANALYSIS_WORDS: &[&str] = &[
    "analyze",
    "analyse",
    "analysis",
    "compare",
    "comparison",
    "evaluate",
    "assess",
    "pros and cons",
    "trade offs",
    "tradeoffs",
    "summarize",
    "summarise",
    "break down",
    "data",
    "numbers",
    "spreadsheet",
    "chart",
    "trend",
    "trends",
    "metrics",
    "root cause",
    "which is better",
];
/// File endings that mark a coding task when said as part of a name ("auth.ts", "main.rs").
const CODE_FILES: &[&str] =
    &["rs", "ts", "tsx", "js", "jsx", "mjs", "py", "go", "rb", "java", "kt", "swift", "c", "cpp", "h", "cs", "php", "sql", "yml", "yaml", "toml", "json", "sh", "css", "html", "vue"];
const QUESTION_WORDS: &[&str] = &["what", "who", "whom", "whose", "where", "when", "why", "how", "which", "is", "are", "was", "were", "does", "do", "did", "should", "would", "will", "can", "could"];
const REQUEST_OPENERS: &[&str] = &["can you", "could you", "would you", "will you", "can u", "please"];

/// Lower case words, with punctuation as spaces, padded so phrases match whole words.
fn padded(text: &str) -> String {
    let words: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    format!(" {} ", words.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn hits(padded: &str, list: &[&str]) -> usize {
    list.iter().filter(|w| padded.contains(&format!(" {w} "))).count()
}

/// True when the text is a question rather than a request ("can you" asks for something).
fn is_question(text: &str) -> bool {
    let p = padded(text);
    let p = p.trim_start();
    if REQUEST_OPENERS.iter().any(|o| p.starts_with(&format!("{o} "))) {
        return false;
    }
    text.trim_end().ends_with('?') || QUESTION_WORDS.iter().any(|w| p.starts_with(&format!("{w} ")))
}

/// What kind of request `text` is, for `agent`.
pub fn kind_of(text: &str, agent: Agent) -> PromptKind {
    let p = padded(text);
    let files = text
        .split_whitespace()
        .filter(|w| {
            let w = w.trim_matches(|c: char| !c.is_alphanumeric());
            w.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && CODE_FILES.contains(&ext.to_ascii_lowercase().as_str()))
        })
        .count();
    let scores = [
        (PromptKind::Code, hits(&p, CODE_WORDS) + 2 * files),
        (PromptKind::Research, hits(&p, RESEARCH_WORDS)),
        (PromptKind::Writing, hits(&p, WRITING_WORDS)),
        (PromptKind::Analysis, hits(&p, ANALYSIS_WORDS)),
    ];
    // The highest score wins; on a tie the earlier kind does (code, research, writing, analysis).
    let (best, score) = scores.iter().fold((PromptKind::General, 0), |acc, &(k, s)| if s > acc.1 { (k, s) } else { acc });
    let kind = if score > 0 {
        best
    } else if is_question(text) {
        PromptKind::Question
    } else {
        PromptKind::General
    };
    match (kind, agent) {
        // A coding agent works in a codebase: a plain request there is a coding task.
        (PromptKind::General, a) if a.codes() => PromptKind::Code,
        // Perplexity answers by searching: a plain request there is research.
        (PromptKind::General, Agent::Perplexity) => PromptKind::Research,
        (k, _) => k,
    }
}

/* --------------------------------------------------------- the guide */

/// The shaping rules the on-device model follows for this kind of request and this agent.
/// One line each: the model is small, and short, consistent rules suit it best.
pub fn guide(kind: PromptKind, agent: Agent) -> String {
    let mut lines = vec![format!("The prompt is for {}. The request is a {} request.", agent.name(), kind.id())];
    lines.extend(kind.rules().iter().map(|s| s.to_string()));
    lines.extend(agent.rules().iter().map(|s| s.to_string()));
    lines.push(format!("Layout: {}", layout_example(kind, agent.layout())));
    lines.push("Leave out any part the speaker did not give. A request of one or two short sentences stays as it is, with no labels.".into());
    lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
}

fn layout_example(kind: PromptKind, layout: Layout) -> &'static str {
    let code = kind == PromptKind::Code;
    match (layout, code) {
        (Layout::Xml, true) => "<task>the change</task>, then <context>where and what happens</context>, <constraints>a dash list</constraints>, <done_when>a dash list</done_when>.",
        (Layout::Xml, false) => "<task>the request</task>, then <context>the background</context>, <requirements>a dash list</requirements>.",
        (Layout::Goal, _) => "\"Goal: ...\", then \"Context: ...\", \"Constraints:\" with a dash list, \"Done when:\" with a dash list.",
        (Layout::ContextFirst, _) => "\"Context: ...\", then \"Requirements:\" with a dash list, then the request itself on the last line.",
        (Layout::Copilot, _) => "\"Goal: ...\", then \"Context: ...\", \"Source: ...\", \"Expectations:\" with a dash list.",
        (Layout::Plain, true) => "the request on the first line, then \"Context: ...\", \"Requirements:\" with a dash list, \"Done when:\" with a dash list.",
        (Layout::Plain, false) => "the request on the first line, then \"Context: ...\", then \"Requirements:\" with a dash list.",
    }
}

/* ------------------------------------------------- the deterministic layout */

const FORMAT_HINTS: &[&str] = &[
    "as a table",
    "in a table",
    "bullet",
    "as json",
    "in json",
    "as a list",
    "in markdown",
    "words or less",
    "words or fewer",
    "under ",
    "one paragraph",
    "step by step",
    "with examples",
    "in spanish",
    "in french",
    "in german",
    "format",
];
/// Context that names where an answer should come from (Copilot's "Source").
const SOURCE_HINTS: &[&str] =
    &["attached", "this file", "the file", "this document", "the document", "this page", "my email", "my emails", "my inbox", "my calendar", "my notes", "from my", "based on", "using the"];

/// The parts of a request, in the speaker's words.
#[derive(Debug, Default)]
struct Parts {
    lead: String,
    context: Vec<String>,
    source: Vec<String>,
    requirements: Vec<String>,
    done: Vec<String>,
}

/// Prompt Mode without the model: the speaker's sentences, ordered and labeled
/// the way `agent` reads best. Short requests pass through untouched.
pub fn shape(text: &str, agent: Agent) -> String {
    let sentences = text.matches(['.', '?', '!']).count();
    if sentences < 2 || text.contains('\n') {
        return text.to_string();
    }
    let kind = kind_of(text, agent);
    let layout = agent.layout();
    let t = task::shape(text);
    let mut parts = Parts { lead: t.goal.clone(), requirements: t.constraints.clone(), ..Default::default() };
    let mut sentences: Vec<String> = t.context.split_inclusive(['.', '?', '!']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
    // No sentence asks for anything, so the first one was taken as the goal: when the speaker asked a
    // question later ("I'm going to Lisbon. What should I see?"), the question is the request.
    if !task::asks(&parts.lead)
        && !parts.lead.ends_with('?')
        && let Some(at) = sentences.iter().position(|s| s.ends_with('?'))
    {
        let question = sentences.remove(at);
        sentences.insert(0, std::mem::replace(&mut parts.lead, question));
    }
    for s in &sentences {
        let l = s.to_ascii_lowercase();
        if FORMAT_HINTS.iter().any(|h| l.contains(h)) {
            parts.requirements.push(s.clone());
        } else if layout == Layout::Copilot && SOURCE_HINTS.iter().any(|h| l.contains(h)) {
            parts.source.push(s.clone());
        } else {
            parts.context.push(s.clone());
        }
    }
    // What the speaker said "done" means; `task::shape` adds a default line when they said none.
    let said_done = t.done_when.iter().filter(|d| !d.starts_with("The change works")).cloned();
    // A coding task keeps its check apart (Claude Code, Codex: what done means); otherwise it is a requirement.
    if kind == PromptKind::Code || layout == Layout::Goal {
        parts.done.extend(said_done);
    } else {
        parts.requirements.extend(said_done);
    }
    if parts.lead.is_empty() || (parts.requirements.is_empty() && parts.context.is_empty() && parts.source.is_empty() && parts.done.is_empty()) {
        return text.to_string();
    }
    render(&parts, layout, kind)
}

fn list(items: &[String]) -> String {
    items.iter().map(|r| format!("- {}", r.trim_end_matches('.'))).collect::<Vec<_>>().join("\n")
}

fn render(p: &Parts, layout: Layout, kind: PromptKind) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let context = p.context.iter().chain(&p.source).cloned().collect::<Vec<_>>().join(" ");
    let requirements_label = if kind == PromptKind::Code { "constraints" } else { "requirements" };
    match layout {
        Layout::Xml => {
            blocks.push(format!("<task>{}</task>", p.lead));
            if !context.is_empty() {
                blocks.push(format!("<context>{context}</context>"));
            }
            if !p.requirements.is_empty() {
                blocks.push(format!("<{requirements_label}>\n{}\n</{requirements_label}>", list(&p.requirements)));
            }
            if !p.done.is_empty() {
                blocks.push(format!("<done_when>\n{}\n</done_when>", list(&p.done)));
            }
        }
        Layout::Goal => {
            blocks.push(format!("Goal: {}", p.lead));
            if !context.is_empty() {
                blocks.push(format!("Context: {context}"));
            }
            if !p.requirements.is_empty() {
                blocks.push(format!("Constraints:\n{}", list(&p.requirements)));
            }
            if !p.done.is_empty() {
                blocks.push(format!("Done when:\n{}", list(&p.done)));
            }
        }
        Layout::Copilot => {
            blocks.push(format!("Goal: {}", p.lead));
            if !p.context.is_empty() {
                blocks.push(format!("Context: {}", p.context.join(" ")));
            }
            if !p.source.is_empty() {
                blocks.push(format!("Source: {}", p.source.join(" ")));
            }
            let expectations: Vec<String> = p.requirements.iter().chain(&p.done).cloned().collect();
            if !expectations.is_empty() {
                blocks.push(format!("Expectations:\n{}", list(&expectations)));
            }
        }
        Layout::ContextFirst => {
            if !context.is_empty() {
                blocks.push(format!("Context: {context}"));
            }
            let requirements: Vec<String> = p.requirements.iter().chain(&p.done).cloned().collect();
            if !requirements.is_empty() {
                blocks.push(format!("Requirements:\n{}", list(&requirements)));
            }
            blocks.push(p.lead.clone());
        }
        Layout::Plain => {
            blocks.push(p.lead.clone());
            if !context.is_empty() {
                blocks.push(format!("Context: {context}"));
            }
            if !p.requirements.is_empty() {
                blocks.push(format!("Requirements:\n{}", list(&p.requirements)));
            }
            if !p.done.is_empty() {
                blocks.push(format!("Done when:\n{}", list(&p.done)));
            }
        }
    }
    blocks.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_agent_from_the_app_the_title_and_the_page() {
        assert_eq!(agent_for("com.anthropic.claudefordesktop", "Claude", None), Agent::Claude);
        assert_eq!(agent_for("com.openai.chat", "ChatGPT", None), Agent::ChatGpt);
        assert_eq!(agent_for("com.openai.codex", "Codex", None), Agent::Codex);
        assert_eq!(agent_for("ai.perplexity.mac", "Perplexity", None), Agent::Perplexity);
        assert_eq!(agent_for("com.todesktop.230313mzl4w4u92", "auth.ts - web", None), Agent::Cursor);
        assert_eq!(agent_for("C:\\Program Files\\Cursor\\Cursor.exe", "main.rs", None), Agent::Cursor);
        assert_eq!(agent_for("com.googlecode.iterm2", "Claude Code", None), Agent::ClaudeCode);
        assert_eq!(agent_for("com.google.chrome", "Claude", Some("https://claude.ai/code/session_1")), Agent::ClaudeCode);
        assert_eq!(agent_for("com.google.chrome", "Claude", Some("https://claude.ai/new")), Agent::Claude);
        assert_eq!(agent_for("com.apple.safari", "Codex", Some("https://chatgpt.com/codex")), Agent::Codex);
        assert_eq!(agent_for("com.apple.safari", "ChatGPT", Some("https://chatgpt.com/c/123")), Agent::ChatGpt);
        assert_eq!(agent_for("com.apple.safari", "Agents", Some("https://cursor.com/agents")), Agent::Cursor);
        assert_eq!(agent_for("com.apple.safari", "Gemini", Some("https://gemini.google.com/app")), Agent::Gemini);
        assert_eq!(agent_for("com.apple.safari", "Copilot", Some("https://copilot.microsoft.com/")), Agent::Copilot);
        assert_eq!(agent_for("com.apple.safari", "x", Some("https://www.perplexity.ai/search")), Agent::Perplexity);
        assert_eq!(agent_for("com.apple.safari", "x", Some("https://chat.deepseek.com/")), Agent::DeepSeek);
        assert_eq!(agent_for("com.apple.safari", "x", Some("https://grok.com/")), Agent::Grok);
        assert_eq!(agent_for("com.apple.safari", "x", Some("https://chat.mistral.ai/chat")), Agent::Mistral);
        assert_eq!(agent_for("com.apple.safari", "x", Some("https://poe.com/")), Agent::Other);
        // No address: the site's name in the tab title.
        assert_eq!(agent_for("com.apple.safari", "Trip ideas - Claude", None), Agent::Claude);
        assert_eq!(agent_for("com.apple.safari", "ChatGPT - Safari", None), Agent::ChatGpt);
        assert_eq!(agent_for("com.apple.safari", "Le Chat", None), Agent::Mistral);
        assert_eq!(agent_for("com.apple.safari", "The Claude Shannon biography", None), Agent::Other);
    }

    #[test]
    fn picks_the_kind_from_the_words() {
        let other = Agent::Other;
        assert_eq!(kind_of("Fix the login bug in auth.ts. It crashes on Safari.", other), PromptKind::Code);
        assert_eq!(kind_of("Add a retry to fetchProfile. Done when the tests pass.", other), PromptKind::Code);
        assert_eq!(kind_of("What is the capital of Peru?", other), PromptKind::Question);
        assert_eq!(kind_of("How long should I boil an egg", other), PromptKind::Question);
        assert_eq!(kind_of("Can you write an email to my landlord about the broken heater?", other), PromptKind::Writing);
        assert_eq!(kind_of("Draft a toast for my sister's wedding. Keep it under two minutes.", other), PromptKind::Writing);
        assert_eq!(kind_of("Find me the latest studies on sleep and memory. Cite your sources.", other), PromptKind::Research);
        assert_eq!(kind_of("Compare these two laptops and give me the pros and cons.", other), PromptKind::Analysis);
        assert_eq!(kind_of("Summarize the trends in these sales numbers.", other), PromptKind::Analysis);
        assert_eq!(kind_of("Plan a birthday party for six kids.", other), PromptKind::General);
        // "Can you ..." asks for something; it is not a question to answer.
        assert_eq!(kind_of("Can you plan a birthday party for six kids?", other), PromptKind::General);
    }

    #[test]
    fn the_agent_moves_a_plain_request() {
        assert_eq!(kind_of("Make the sidebar collapse on small screens.", Agent::ClaudeCode), PromptKind::Code);
        assert_eq!(kind_of("Make the sidebar collapse on small screens.", Agent::Codex), PromptKind::Code);
        assert_eq!(kind_of("Make the sidebar collapse on small screens.", Agent::ChatGpt), PromptKind::General);
        assert_eq!(kind_of("Good ramen near Union Square.", Agent::Perplexity), PromptKind::Research);
        // A question stays a question, even for a coding agent.
        assert_eq!(kind_of("Where is the session token stored?", Agent::Codex), PromptKind::Question);
    }

    #[test]
    fn the_guide_follows_the_kind_and_the_agent() {
        let claude_code = guide(PromptKind::Code, Agent::ClaudeCode);
        assert!(claude_code.contains("for Claude Code") && claude_code.contains("XML tags") && claude_code.contains("<done_when>"), "{claude_code}");
        assert!(claude_code.contains("how to check it is done"));
        let codex = guide(PromptKind::Code, Agent::Codex);
        assert!(codex.contains("Goal:") && codex.contains("Done when:") && codex.contains("not a list of steps"), "{codex}");
        let gemini = guide(PromptKind::Question, Agent::Gemini);
        assert!(gemini.contains("request itself on the last line") && gemini.contains("keep it a question"), "{gemini}");
        let copilot = guide(PromptKind::Writing, Agent::Copilot);
        assert!(copilot.contains("Source") && copilot.contains("audience"), "{copilot}");
        let perplexity = guide(PromptKind::Research, Agent::Perplexity);
        assert!(perplexity.contains("searchable") && perplexity.contains("Add no examples"), "{perplexity}");
        // Every guide keeps to the speaker's words, one rule per line, and never asks the model to answer.
        for kind in [PromptKind::Code, PromptKind::Question, PromptKind::Writing, PromptKind::Research, PromptKind::Analysis, PromptKind::General] {
            for agent in [
                Agent::Claude,
                Agent::ClaudeCode,
                Agent::ChatGpt,
                Agent::Codex,
                Agent::Cursor,
                Agent::Gemini,
                Agent::Copilot,
                Agent::Perplexity,
                Agent::DeepSeek,
                Agent::Grok,
                Agent::Mistral,
                Agent::Other,
            ] {
                let g = guide(kind, agent);
                assert!(g.contains("Leave out any part the speaker did not give"), "{g}");
                assert!(g.lines().all(|l| l.starts_with("- ")), "{g}");
                assert!(g.len() < 1400, "{kind:?} {agent:?} is {} bytes", g.len());
            }
        }
    }

    #[test]
    fn shapes_for_each_agent() {
        let said = "I'm planning a trip to Lisbon in May. Can you suggest a three day itinerary. Keep it walkable. Put it in a table.";
        assert_eq!(shape(said, Agent::Other), "Suggest a three day itinerary.\n\nContext: I'm planning a trip to Lisbon in May.\n\nRequirements:\n- Keep it walkable\n- Put it in a table");
        assert_eq!(shape(said, Agent::ChatGpt), shape(said, Agent::Other));
        assert_eq!(
            shape(said, Agent::Claude),
            "<task>Suggest a three day itinerary.</task>\n\n<context>I'm planning a trip to Lisbon in May.</context>\n\n<requirements>\n- Keep it walkable\n- Put it in a table\n</requirements>"
        );
        assert_eq!(shape(said, Agent::Gemini), "Context: I'm planning a trip to Lisbon in May.\n\nRequirements:\n- Keep it walkable\n- Put it in a table\n\nSuggest a three day itinerary.");

        let bug = "The profile page is flaky. Can you add a retry to fetchProfile. Don't touch the auth code. Done when the profile tests pass.";
        assert_eq!(
            shape(bug, Agent::Codex),
            "Goal: Add a retry to fetchProfile.\n\nContext: The profile page is flaky.\n\nConstraints:\n- Don't touch the auth code\n\nDone when:\n- The profile tests pass"
        );
        assert_eq!(
            shape(bug, Agent::ClaudeCode),
            "<task>Add a retry to fetchProfile.</task>\n\n<context>The profile page is flaky.</context>\n\n<constraints>\n- Don't touch the auth code\n</constraints>\n\n<done_when>\n- The profile tests pass\n</done_when>"
        );

        let report = "I need a summary of the Q3 launch. Use the attached slides. Keep it under 200 words.";
        assert_eq!(shape(report, Agent::Copilot), "Goal: I need a summary of the Q3 launch.\n\nSource: Use the attached slides.\n\nExpectations:\n- Keep it under 200 words");

        // Background first and the question after it: the question is what is asked.
        assert_eq!(
            shape("I'm going to Lisbon in May. What should I see in three days? Keep it walkable.", Agent::Other),
            "What should I see in three days?\n\nContext: I'm going to Lisbon in May.\n\nRequirements:\n- Keep it walkable"
        );

        // Short requests and text that already has lines stay as said.
        assert_eq!(shape("What is the capital of Peru?", Agent::Claude), "What is the capital of Peru?");
        assert_eq!(shape("Fix it.\n- now", Agent::Codex), "Fix it.\n- now");
    }
}
