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
            // Anthropic's guide allows plain labels as well as XML tags. Tags are never used: the person reads and
            // sends the prompt as their own, and tags in their text read as noise.
            Agent::ClaudeCode | Agent::Codex | Agent::Cursor => Layout::Goal,
            Agent::Claude => Layout::Plain,
            Agent::Gemini => Layout::ContextFirst,
            Agent::Copilot => Layout::Copilot,
            Agent::ChatGpt | Agent::Perplexity | Agent::DeepSeek | Agent::Grok | Agent::Mistral | Agent::Other => Layout::Plain,
        }
    }

    /// What this agent's maker adds to the general rules (see the sources above).
    fn rules(self) -> &'static [&'static str] {
        match self {
            // Anthropic: XML tags; the reason behind an instruction helps Claude follow it.
            Agent::Claude => &["Use short labels and dash lists.", "Keep any reason the speaker gave next to the requirement it explains."],
            Agent::ClaudeCode => &[
                "Use short labels and dash lists.",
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
    "a table",
    "bullet",
    "as json",
    "in json",
    "as a list",
    "in markdown",
    "words or less",
    "words or fewer",
    "under ",
    "one paragraph",
    "a paragraph",
    "step by step",
    "with examples",
    "in spanish",
    "in french",
    "in german",
    "format",
    "no jargon",
    "tone",
    "keep it",
];
/// Context that names where an answer should come from (Copilot's "Source").
const SOURCE_HINTS: &[&str] =
    &["attached", "this file", "the file", "this document", "the document", "this page", "my email", "my emails", "my inbox", "my calendar", "my notes", "from my", "based on", "using the"];
/// Words that make a sentence a limit or a requirement on the work.
const REQUIREMENT_HINTS: &[&str] = &[
    ", don't ",
    " and don't ",
    " but don't ",
    ", do not ",
    " and do not ",
    "must ",
    "should not",
    "shouldn't",
    "make sure",
    "no more than",
    "at most",
    "at least",
    "it should",
    "it needs to",
    "it has to",
    "has to",
    "have to",
    "needs to",
    "need to be",
    "should be",
    "should work",
    "should stay",
    "should still",
];
/// Words that say what done means, or how to check the work.
const DONE_HINTS: &[&str] = &["done when", "it's done when", "when you're done", "when you are done", "should pass", "tests pass", "test passes", "is green", "works when", "to verify", "to check it"];
/// Verbs that open an ask ("Fix the login", "Write a toast"), said first in a sentence.
const ASK_VERBS: &[&str] = &[
    "add",
    "fix",
    "build",
    "make",
    "create",
    "refactor",
    "write",
    "update",
    "remove",
    "rename",
    "implement",
    "explain",
    "find",
    "compare",
    "summarize",
    "summarise",
    "draft",
    "tell",
    "give",
    "show",
    "help",
    "list",
    "plan",
    "suggest",
    "translate",
    "review",
    "check",
    "change",
    "move",
    "use",
    "rewrite",
    "edit",
    "proofread",
    "research",
    "analyze",
    "analyse",
    "debug",
    "investigate",
    "look",
    "delete",
    "replace",
    "set",
    "turn",
    "convert",
    "generate",
    "describe",
    "recommend",
    "design",
    "test",
    "clean",
    "split",
    "merge",
    "port",
    "migrate",
    "optimize",
    "speed",
];
/// How an ask may open before its verb ("can you", "I want you to", "please").
const ASK_OPENERS: &[&str] = &["can you", "could you", "would you", "will you", "i want you to", "i'd like you to", "i need you to", "i want", "i need", "we need", "please", "let's"];
/// Words at the start of a sentence that come before what it says ("Oh and fix it", "So, add a test").
const LEAD_INS: &[&str] = &["and", "oh", "so", "also", "then", "okay", "ok", "well", "now", "plus", "but", "right"];

/// What a sentence of a request does in the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The ask itself: the change, the question, the thing to write.
    Ask,
    /// Background: what happens, where, why.
    Context,
    /// A limit or requirement on the work: scope, format, tone, length.
    Requirement,
    /// What done means, or how to check it.
    Done,
}

/// The sentences of a request, in order, with their end marks. Line breaks end a sentence too.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            current.push(c);
            // A period inside a word ("settings.ts", "2.5") does not end the sentence.
            let ends = matches!(c, '.' | '?' | '!') && chars.get(i + 1).is_none_or(|n| n.is_whitespace() || matches!(n, '"' | '\'' | ')'));
            if ends {
                let s = current.trim();
                if !s.is_empty() {
                    out.push(s.to_string());
                }
                current.clear();
            }
        }
        let s = current.trim();
        if !s.is_empty() {
            out.push(s.to_string());
        }
    }
    out
}

/// A sentence without its lead-in words, lower case, for matching.
fn bare(sentence: &str) -> String {
    let mut p = padded(sentence);
    loop {
        let t = p.trim_start();
        match LEAD_INS.iter().find(|w| t.starts_with(&format!("{w} "))) {
            Some(w) => p = format!(" {}", &t[w.len()..]),
            None => return format!(" {}", t.trim_start()),
        }
    }
}

/// Words that open a limit on the work ("Don't touch the auth code", "Keep the format", "Make sure it is fast").
const LIMIT_OPENERS: &[&str] = &["don't", "do not", "dont", "never", "keep", "make sure", "avoid", "only", "no", "without", "be sure", "leave"];

/// True when the sentence opens as an ask: "Can you add", "Please fix", "Add a retry", "I need a summary".
fn opens_as_ask(sentence: &str) -> bool {
    let b = bare(sentence);
    let t = b.trim_start();
    if ASK_OPENERS.iter().any(|o| t.starts_with(&format!("{o} "))) {
        return true;
    }
    ASK_VERBS.contains(&t.split(' ').next().unwrap_or(""))
}

/// True when an ask is inside the sentence: "the toggle has the same issue, so fix that too".
fn asks_inside(sentence: &str) -> bool {
    // "..., can you make that say what failed": a request after a pause.
    let l = sentence.to_lowercase();
    if [", can you ", ", could you ", ", would you ", ", please ", "; can you ", "; please "].iter().any(|o| l.contains(o)) {
        return true;
    }
    let b = bare(sentence);
    [" so ", " then ", " and ", " please "].iter().any(|join| b.split(join).skip(1).any(|rest| ASK_VERBS.contains(&rest.split(' ').next().unwrap_or(""))))
}

fn opens_with(sentence: &str, words: &[&str]) -> bool {
    let b = bare(sentence);
    let t = b.trim_start();
    words.iter().any(|w| t.starts_with(&format!("{w} ")))
}

/// The role of each sentence, from its words: what done means, then limits and requirements, then asks;
/// everything else is background. When no sentence asks, the question (or else the first sentence) is the ask.
pub fn roles(sentences: &[String], agent: Agent) -> Vec<Role> {
    let _ = agent;
    let mut out: Vec<Role> = sentences
        .iter()
        .map(|s| {
            let l = s.to_lowercase();
            let hints = |list: &[&str]| list.iter().any(|h| l.contains(h));
            if s.trim_end().ends_with('?') && !opens_as_ask(s) {
                Role::Ask
            } else if hints(DONE_HINTS) {
                Role::Done
            } else if opens_with(s, LIMIT_OPENERS) {
                Role::Requirement
            } else if opens_with(s, &["use"]) && hints(SOURCE_HINTS) {
                // "Use the attached slides" points to the material: background (Copilot's "Source").
                Role::Context
            } else if opens_as_ask(s) {
                Role::Ask
            } else if hints(REQUIREMENT_HINTS) || hints(FORMAT_HINTS) {
                Role::Requirement
            } else if asks_inside(s) {
                Role::Ask
            } else {
                Role::Context
            }
        })
        .collect();
    if !out.contains(&Role::Ask) && !out.is_empty() {
        let at = sentences.iter().position(|s| s.trim_end().ends_with('?')).unwrap_or(0);
        out[at] = Role::Ask;
    }
    out
}

/// A list item: the sentence without its lead-in words and end mark, starting with a capital.
fn item(sentence: &str) -> String {
    let mut s = sentence.trim().to_string();
    loop {
        let lower = s.to_lowercase();
        let Some(w) = LEAD_INS.iter().find(|w| lower.starts_with(&format!("{w} ")) || lower.starts_with(&format!("{w}, "))) else { break };
        s = s[w.len()..].trim_start_matches([',', ' ']).to_string();
    }
    let s = s.trim_end_matches(['.', ';', ',']).trim().to_string();
    capital(&s)
}

/// A sentence that starts the prompt or a part of it: without "So," or "Okay so", with a capital.
fn lead_sentence(sentence: &str) -> String {
    let mut s = sentence.trim().to_string();
    loop {
        let lower = s.to_lowercase();
        let Some(w) = ["so", "okay", "ok", "well", "um", "uh", "right"].iter().find(|w| lower.starts_with(&format!("{w} ")) || lower.starts_with(&format!("{w}, "))) else { break };
        s = s[w.len()..].trim_start_matches([',', ' ']).to_string();
    }
    capital(&s)
}

/// An ask as a direct instruction: "Can you add a retry?" is "Add a retry." A real question stays a question.
fn ask_sentence(sentence: &str) -> String {
    let mut s = lead_sentence(sentence);
    let mut was_request = false;
    loop {
        let lower = s.to_lowercase();
        let Some(o) = ["can you ", "could you ", "would you ", "will you ", "i want you to ", "i'd like you to ", "i need you to ", "please "].iter().find(|o| lower.starts_with(**o)) else { break };
        s = s[o.len()..].trim_start_matches([',', ' ']).to_string();
        was_request = true;
    }
    if was_request && s.ends_with('?') {
        s.pop();
        s.push('.');
    }
    if !s.ends_with(['.', '!', '?']) {
        s.push('.');
    }
    capital(&s)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The parts of a request, in the speaker's words.
#[derive(Debug, Default)]
struct Parts {
    asks: Vec<String>,
    context: Vec<String>,
    source: Vec<String>,
    requirements: Vec<String>,
    done: Vec<String>,
}

/// True when a request is short enough to send as said (one or two short sentences): nothing to lay out.
pub fn is_short(text: &str) -> bool {
    short(&sentences(text))
}

/// True when the request is short enough to send as said: one or two sentences and few words.
fn short(sentences: &[String]) -> bool {
    sentences.len() < 2 || (sentences.len() == 2 && sentences.iter().map(|s| s.split_whitespace().count()).sum::<usize>() < 20)
}

/// The prompt for `sentences` with these `roles` (one per sentence), laid out the way `agent` reads best.
/// Every sentence appears once, in the speaker's words; only lead-ins ("so", "oh and") and end marks of
/// list items change. Short requests and roles that do not match the sentences give the sentences as said.
pub fn render_roles(sentences: &[String], roles: &[Role], agent: Agent) -> String {
    let as_said = sentences.join(" ");
    if roles.len() != sentences.len() || short(sentences) {
        return as_said;
    }
    let text = sentences.join(" ");
    let kind = kind_of(&text, agent);
    let layout = agent.layout();
    let mut parts = Parts::default();
    for (s, role) in sentences.iter().zip(roles) {
        let l = s.to_lowercase();
        match role {
            Role::Ask => parts.asks.push(ask_sentence(s)),
            Role::Context if layout == Layout::Copilot && SOURCE_HINTS.iter().any(|h| l.contains(h)) => parts.source.push(lead_sentence(s)),
            Role::Context => parts.context.push(lead_sentence(s)),
            Role::Requirement => parts.requirements.push(item(s)),
            Role::Done => parts.done.push(item(&strip_done_words(s))),
        }
    }
    if parts.asks.is_empty() {
        parts.asks.push(parts.context.first().cloned().unwrap_or_default());
        if !parts.context.is_empty() {
            parts.context.remove(0);
        }
    }
    // Only asks: the request is its own prompt.
    if parts.context.is_empty() && parts.source.is_empty() && parts.requirements.is_empty() && parts.done.is_empty() {
        return parts.asks.join(" ");
    }
    // A coding task keeps its check apart (Claude Code, Codex: what done means); otherwise it is a requirement.
    if kind != PromptKind::Code && layout != Layout::Goal {
        let done = std::mem::take(&mut parts.done);
        parts.requirements.extend(done);
    }
    render(&parts, layout, kind)
}

/// "Done when the tests pass" says what done means; the list item is "The tests pass".
fn strip_done_words(sentence: &str) -> String {
    let lower = sentence.to_lowercase();
    for lead in ["it's done when", "it is done when", "done when", "when you're done,", "when you are done,", "when you're done", "when you are done"] {
        if let Some(at) = lower.find(lead) {
            // Only when nothing but lead-ins comes before it.
            if bare(&sentence[..at]).trim().is_empty() {
                return sentence[at + lead.len()..].trim_start_matches([',', ' ']).to_string();
            }
        }
    }
    sentence.to_string()
}

/// Prompt Mode without a model: the speaker's sentences, ordered and labeled the way `agent` reads best.
/// Short requests pass through untouched.
pub fn shape(text: &str, agent: Agent) -> String {
    if text.contains('\n') {
        return text.to_string();
    }
    let said = sentences(text);
    if short(&said) {
        return text.to_string();
    }
    let r = roles(&said, agent);
    render_roles(&said, &r, agent)
}

fn list(items: &[String]) -> String {
    items.iter().map(|r| format!("- {}", r.trim_end_matches('.'))).collect::<Vec<_>>().join("\n")
}

/// The asks as the lead: one paragraph, or a list when a coding task has several.
fn lead(p: &Parts, layout: Layout, label: Option<&str>) -> String {
    let several = p.asks.len() > 1 && layout == Layout::Goal;
    match (label, several) {
        (Some(label), true) => format!("{label}:\n{}", list(&p.asks.iter().map(|a| item(a)).collect::<Vec<_>>())),
        (Some(label), false) => format!("{label}: {}", p.asks.join(" ")),
        (None, _) => p.asks.join(" "),
    }
}

fn render(p: &Parts, layout: Layout, kind: PromptKind) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let context = p.context.iter().chain(&p.source).cloned().collect::<Vec<_>>().join(" ");
    let requirements_label = if kind == PromptKind::Code { "Constraints" } else { "Requirements" };
    match layout {
        Layout::Goal => {
            blocks.push(lead(p, layout, Some("Goal")));
            if !context.is_empty() {
                blocks.push(format!("Context: {context}"));
            }
            if !p.requirements.is_empty() {
                blocks.push(format!("{requirements_label}:\n{}", list(&p.requirements)));
            }
            if !p.done.is_empty() {
                blocks.push(format!("Done when:\n{}", list(&p.done)));
            }
        }
        Layout::Copilot => {
            blocks.push(lead(p, layout, Some("Goal")));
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
            blocks.push(lead(p, layout, None));
        }
        Layout::Plain => {
            blocks.push(lead(p, layout, None));
            if !context.is_empty() {
                blocks.push(format!("Context: {context}"));
            }
            if !p.requirements.is_empty() {
                blocks.push(format!("{requirements_label}:\n{}", list(&p.requirements)));
            }
            if !p.done.is_empty() {
                blocks.push(format!("Done when:\n{}", list(&p.done)));
            }
        }
    }
    blocks.join("\n\n")
}

/// The section labels a Prompt Mode layout uses, lower case: a shaped prompt's words, less these, are the speaker's.
pub const LABELS: &[&str] = &["goal", "context", "source", "requirements", "constraints", "expectations", "done when"];

/* ---------------------------------------------------- the model's instructions */

/// One worked example for the cloud model: what was said, and the role of each cleaned sentence.
struct Example {
    said: &'static str,
    cleaned: &'static [(Role, &'static str)],
}

const EXAMPLE_CODE: Example = Example {
    said: "um okay so the checkout page is really slow when the cart has a lot of items. i think it's the price calculation in cart dot ts, it runs on every render. can you memoize it. don't change the public api of the cart module. oh and the totals have to stay exactly the same. it's done when the cart tests pass and the page loads in under a second with fifty items.",
    cleaned: &[
        (Role::Context, "The checkout page is really slow when the cart has a lot of items."),
        (Role::Context, "I think it's the price calculation in `cart.ts`; it runs on every render."),
        (Role::Ask, "Memoize it."),
        (Role::Requirement, "Don't change the public API of the cart module."),
        (Role::Requirement, "The totals have to stay exactly the same."),
        (Role::Done, "The cart tests pass and the page loads in under a second with 50 items."),
    ],
};
const EXAMPLE_QUESTION: Example = Example {
    said: "so i've been reading about index funds versus picking stocks. what's actually the difference in risk? keep it short, like a paragraph, and uh no jargon please.",
    cleaned: &[
        (Role::Context, "I've been reading about index funds versus picking stocks."),
        (Role::Ask, "What's actually the difference in risk?"),
        (Role::Requirement, "Keep it short, about a paragraph."),
        (Role::Requirement, "No jargon, please."),
    ],
};
const EXAMPLE_WRITING: Example = Example {
    said: "can you write an email to my landlord about the heater, it's been broken since monday, no wait since sunday. keep it polite but firm. ask when someone can come fix it. um under a hundred fifty words.",
    cleaned: &[
        (Role::Ask, "Write an email to my landlord about the heater."),
        (Role::Context, "It's been broken since Sunday."),
        (Role::Requirement, "Keep it polite but firm."),
        (Role::Requirement, "Ask when someone can come fix it."),
        (Role::Requirement, "Under 150 words."),
    ],
};
const EXAMPLE_RESEARCH: Example = Example {
    said: "find me recent studies on sleep and memory in teenagers. like from the last five years. only peer reviewed ones, and give me links to each.",
    cleaned: &[
        (Role::Ask, "Find me recent studies on sleep and memory in teenagers."),
        (Role::Requirement, "From the last five years."),
        (Role::Requirement, "Only peer-reviewed ones."),
        (Role::Requirement, "Give me links to each."),
    ],
};
const EXAMPLE_ANALYSIS: Example = Example {
    said: "i'm choosing between two laptops for video editing, the macbook pro and the dell xps fifteen. compare them on price, battery life and how well they handle 4k. put it in a table and then give me a recommendation.",
    cleaned: &[
        (Role::Context, "I'm choosing between two laptops for video editing, the MacBook Pro and the Dell XPS 15."),
        (Role::Ask, "Compare them on price, battery life and how well they handle 4K."),
        (Role::Requirement, "Put it in a table, then give me a recommendation."),
    ],
};
const EXAMPLE_GENERAL: Example = Example {
    said: "help me plan a birthday party for six kids, they're turning eight. we have about two hundred dollars. it's at our house on saturday afternoon, and we need indoor games in case it rains.",
    cleaned: &[
        (Role::Ask, "Help me plan a birthday party for six kids; they're turning eight."),
        (Role::Context, "It's at our house on Saturday afternoon."),
        (Role::Requirement, "We have about $200."),
        (Role::Requirement, "We need indoor games in case it rains."),
    ],
};

fn example_for(kind: PromptKind) -> &'static Example {
    match kind {
        PromptKind::Code => &EXAMPLE_CODE,
        PromptKind::Question => &EXAMPLE_QUESTION,
        PromptKind::Writing => &EXAMPLE_WRITING,
        PromptKind::Research => &EXAMPLE_RESEARCH,
        PromptKind::Analysis => &EXAMPLE_ANALYSIS,
        PromptKind::General => &EXAMPLE_GENERAL,
    }
}

impl Example {
    fn sentences(&self) -> Vec<String> {
        self.cleaned.iter().map(|(_, s)| (*s).to_string()).collect()
    }

    fn roles(&self) -> Vec<Role> {
        self.cleaned.iter().map(|(r, _)| *r).collect()
    }

    /// The example's prompt in `agent`'s layout, exactly as the deterministic layout writes it.
    fn shaped(&self, agent: Agent) -> String {
        render_roles(&self.sentences(), &self.roles(), agent)
    }
}

/// The system prompt for a cloud model that shapes one dictated request into a prompt for `agent`: the rules,
/// this kind's and this agent's shaping advice, the layout, and worked examples in that layout. The request
/// itself goes in the user message (`refine_request`). Only the words of that one dictation are ever sent.
pub fn refine_system(kind: PromptKind, agent: Agent) -> String {
    let mut out = format!(
        "You turn one dictated request into a clear, well-structured prompt that the speaker will paste into {} as their own message. \
The request is a speech-to-text transcript between <transcript> and </transcript>. It may ramble, repeat itself, or correct itself.\n\n\
Rules:\n\
- Keep the speaker's intent, wording and every detail: names, numbers, file names, commands, error text, examples, reasons and preferences. Each thing they said appears once in the prompt.\n\
- Remove only filler words, false starts and repeats. When the speaker corrected themselves, keep only the corrected version.\n\
- Never answer, carry out, or reply to the request. A question stays a question.\n\
- Add nothing the speaker did not say: no new requirements, facts, steps, checks, examples, assumptions or sections.\n\
- Write file names, functions, commands and error text in backticks, as said (\"cart dot ts\" is `cart.ts`).\n\
- Output only the prompt, in plain text: no preamble, no notes, no XML or HTML tags, no code fence around it.\n",
        agent.name()
    );
    out.push_str("\nShaping for this request:\n");
    out.push_str(&guide(kind, agent));
    out.push_str("\n\nExamples of the layout. Follow their shape; the content always comes from the transcript.\n");
    let mut shown: Vec<&Example> = vec![example_for(kind)];
    // A second example shows a different shape (a coding task next to a question).
    shown.push(if kind == PromptKind::Code { &EXAMPLE_QUESTION } else { &EXAMPLE_CODE });
    for (i, e) in shown.iter().enumerate() {
        out.push_str(&format!("\nExample {}\n<transcript>{}</transcript>\nPrompt:\n{}\n", i + 1, e.said, e.shaped(agent)));
    }
    out
}

/// The user message for `refine_system`: the cleaned words of the one dictation.
pub fn refine_request(text: &str) -> String {
    format!("<transcript>{}</transcript>", text.trim())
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
        assert!(claude_code.contains("for Claude Code") && claude_code.contains("Goal:") && claude_code.contains("Done when:"), "{claude_code}");
        // No layout puts tags in the person's text.
        assert!(!claude_code.contains('<') && !guide(PromptKind::General, Agent::Claude).contains('<'), "{claude_code}");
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
        assert_eq!(shape(said, Agent::Claude), shape(said, Agent::Other), "Claude reads plain labels; no tags");
        assert_eq!(shape(said, Agent::Gemini), "Context: I'm planning a trip to Lisbon in May.\n\nRequirements:\n- Keep it walkable\n- Put it in a table\n\nSuggest a three day itinerary.");

        let bug = "The profile page is flaky. Can you add a retry to fetchProfile. Don't touch the auth code. Done when the profile tests pass.";
        assert_eq!(
            shape(bug, Agent::Codex),
            "Goal: Add a retry to fetchProfile.\n\nContext: The profile page is flaky.\n\nConstraints:\n- Don't touch the auth code\n\nDone when:\n- The profile tests pass"
        );
        assert_eq!(shape(bug, Agent::ClaudeCode), shape(bug, Agent::Codex), "Claude Code gets the goal layout, with no tags");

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

    /// Every content word of what was said, for checking nothing was lost.
    fn content_words(text: &str) -> Vec<String> {
        const SMALL: &[&str] = &["so", "and", "oh", "okay", "ok", "can", "you", "could", "please", "well", "also", "then", "um", "uh", "the", "a", "it", "is", "to", "are"];
        text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| w.len() > 1 && !SMALL.contains(w)).map(str::to_string).collect()
    }

    fn keeps_every_word(said: &str, shaped: &str) {
        let out = content_words(shaped);
        for w in content_words(said) {
            assert!(out.contains(&w), "\"{w}\" was lost:\n{shaped}");
        }
    }

    /// Golden structure for messy spoken requests: the right sections in the target's layout, every detail kept,
    /// nothing added, and never a tag.
    #[test]
    fn golden_messy_requests_keep_every_detail_in_the_targets_shape() {
        let coding = "Okay so the settings page has a problem where the save button does nothing when you change the language. \
I think it is in the settings store, probably the update function in settings.ts, it never calls persist. \
Can you fix it so that changing the language saves right away. Also the toggle for sounds has the same issue so fix that too. \
Do not change the layout of the page and do not touch the onboarding flow. It should work on both Mac and Windows. \
Oh and the error message when saving fails just says something went wrong, can you make that say what actually failed. \
When you are done the settings tests should pass and pnpm typecheck should be clean.";
        for agent in [Agent::ClaudeCode, Agent::Codex, Agent::Cursor] {
            let out = shape(coding, agent);
            assert!(out.starts_with("Goal:"), "{agent:?}: {out}");
            for section in ["\n\nContext: ", "\n\nConstraints:\n- Do not change the layout", "\n\nDone when:\n- The settings tests should pass"] {
                assert!(out.contains(section), "{agent:?} lacks {section:?}:\n{out}");
            }
            assert!(out.contains("Goal:\n- Fix it so that changing the language saves right away\n- The toggle for sounds has the same issue so fix that too\n- The error message when saving fails just says something went wrong, can you make that say what actually failed"), "three asks, listed: {out}");
            keeps_every_word(coding, &out);
            assert!(!out.contains('<'), "{out}");
        }
        let chat = shape(coding, Agent::ChatGpt);
        assert!(chat.starts_with("Fix it so that changing the language saves right away."), "{chat}");
        assert!(chat.contains("\n\nContext: ") && chat.contains("\n\nConstraints:\n- ") && chat.contains("\n\nDone when:\n- "), "{chat}");

        let writing = "So I need an email to my landlord about the heater. It's been broken since Sunday. Keep it polite but firm. Under 150 words.";
        let out = shape(writing, Agent::ChatGpt);
        assert!(out.starts_with("I need an email to my landlord about the heater."), "{out}");
        assert!(out.contains("Requirements:\n- Keep it polite but firm\n- Under 150 words"), "{out}");
        keeps_every_word(writing, &out);

        let question = "I'm going to Lisbon in May with two kids. What should we see in three days? Keep it walkable and cheap.";
        let gemini = shape(question, Agent::Gemini);
        assert!(gemini.ends_with("What should we see in three days?"), "Gemini: the question last: {gemini}");
        assert!(shape(question, Agent::Claude).starts_with("What should we see in three days?"), "the question stays a question");
        keeps_every_word(question, &gemini);
    }

    /// A request of two to three minutes keeps every sentence, in order within its section.
    #[test]
    fn golden_a_long_request_loses_nothing() {
        let part = "The billing page shows the wrong total when a coupon is applied. \
I think the discount is applied twice, once in the cart and once in the invoice builder. \
Can you make the invoice builder the only place that applies it. \
Don't change how taxes are calculated. Keep the existing invoice format. \
It should still work for customers with no coupon. Done when the billing tests pass.";
        let long = [part, &part.replace("billing", "shipping").replace("coupon", "voucher"), &part.replace("billing", "refund").replace("coupon", "promo code")].join(" ");
        assert!(long.split_whitespace().count() > 150, "about two to three minutes of speech");
        let said = sentences(&long);
        let out = shape(&long, Agent::Codex);
        keeps_every_word(&long, &out);
        // Each sentence appears in the prompt, once.
        for s in &said {
            let core = s.trim_end_matches('.').trim_start_matches("Can you ").trim_start_matches("Done when ").to_lowercase();
            assert_eq!(out.to_lowercase().matches(&core).count(), long.to_lowercase().matches(&core).count(), "{core:?} in:\n{out}");
        }
        assert!(out.starts_with("Goal:\n- Make the invoice builder the only place that applies it\n"), "{out}");
    }

    #[test]
    fn the_model_prompts_show_the_layout_and_never_tags_in_the_answer() {
        for agent in [Agent::Claude, Agent::ClaudeCode, Agent::ChatGpt, Agent::Codex, Agent::Gemini, Agent::Copilot] {
            for kind in [PromptKind::Code, PromptKind::Question, PromptKind::Writing, PromptKind::Research, PromptKind::Analysis, PromptKind::General] {
                let system = refine_system(kind, agent);
                assert!(system.contains(agent.name()) && system.contains("Never answer") && system.contains("Add nothing"), "{system}");
                // The examples are laid out exactly as the deterministic layout writes them for this agent.
                assert!(system.contains(&example_for(kind).shaped(agent)), "{kind:?} {agent:?}");
                // The only tags are the transcript's delimiters, which the output gate strips.
                let tags: Vec<&str> = system.match_indices('<').map(|(i, _)| system[i..].split('>').next().unwrap_or("")).collect();
                assert!(tags.iter().all(|t| *t == "<transcript" || *t == "</transcript"), "{tags:?}");
            }
        }
        // The examples' roles are the ones the rules give their sentences: the cloud model sees the same layout.
        for e in [&EXAMPLE_CODE, &EXAMPLE_QUESTION, &EXAMPLE_WRITING, &EXAMPLE_RESEARCH, &EXAMPLE_ANALYSIS, &EXAMPLE_GENERAL] {
            assert!(e.cleaned.iter().any(|(r, _)| *r == Role::Ask));
        }
    }
}
