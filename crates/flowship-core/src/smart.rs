//! Smart mode: Flow knows where it is typing.
//!
//! The app (bundle id on macOS, executable name on Windows), the window title,
//! and for browsers the page URL decide an `AppKind`. The kind picks the writing
//! style category and the app mode: Prompt Mode for AI chat apps, code-aware
//! output in editors and terminals. Names from context live in `text.rs`.

use crate::task;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    AiChat,
    Code,
    Terminal,
    Email,
    WorkChat,
    PersonalChat,
    Notes,
    Browser,
    Other,
}

/// Wispr-style categories for writing styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleCategory {
    Personal,
    Work,
    Email,
    Other,
    /// No style: code, terminals, and AI chat keep the speaker's casing and punctuation choices.
    None,
}

impl AppKind {
    pub fn style_category(self) -> StyleCategory {
        match self {
            AppKind::PersonalChat => StyleCategory::Personal,
            AppKind::WorkChat => StyleCategory::Work,
            AppKind::Email => StyleCategory::Email,
            AppKind::Notes | AppKind::Other | AppKind::Browser => StyleCategory::Other,
            AppKind::AiChat | AppKind::Code | AppKind::Terminal => StyleCategory::None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            AppKind::AiChat => "ai-chat",
            AppKind::Code => "code",
            AppKind::Terminal => "terminal",
            AppKind::Email => "email",
            AppKind::WorkChat => "work-chat",
            AppKind::PersonalChat => "personal-chat",
            AppKind::Notes => "notes",
            AppKind::Browser => "browser",
            AppKind::Other => "other",
        }
    }

    /// The label the speech bubble shows when Smart mode changes behavior.
    pub fn mode_label(self) -> Option<&'static str> {
        match self {
            AppKind::AiChat => Some("prompt"),
            AppKind::Code | AppKind::Terminal => Some("code"),
            _ => None,
        }
    }
}

const AI_CHAT_APPS: &[&str] = &[
    "com.openai.chat",
    "com.anthropic.claudefordesktop",
    "ai.perplexity.mac",
    "com.google.gemini",
    "com.microsoft.copilot",
    "chatgpt.exe",
    "claude.exe",
    "perplexity.exe",
    "copilot.exe",
];
const AI_CHAT_HOSTS: &[&str] = &[
    "chatgpt.com",
    "chat.openai.com",
    "claude.ai",
    "gemini.google.com",
    "aistudio.google.com",
    "perplexity.ai",
    "copilot.microsoft.com",
    "chat.deepseek.com",
    "grok.com",
    "chat.mistral.ai",
    "poe.com",
    "meta.ai",
    "huggingface.co/chat",
    "t3.chat",
];
const AI_CHAT_TITLES: &[&str] = &[
    "chatgpt",
    "claude",
    "gemini",
    "perplexity",
    "copilot",
    "deepseek",
    "grok",
    "le chat",
    "poe",
];
const CODE_APPS: &[&str] = &[
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "dev.zed.zed",
    "com.apple.dt.xcode",
    "com.sublimetext.4",
    "com.panic.nova",
    "code.exe",
    "cursor.exe",
    "windsurf.exe",
    "zed.exe",
    "devenv.exe",
    "sublime_text.exe",
];
const TERMINAL_APPS: &[&str] = &[
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "io.alacritty",
    "windowsterminal.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "wezterm-gui.exe",
];
const EMAIL_APPS: &[&str] = &[
    "com.apple.mail",
    "com.microsoft.outlook",
    "com.readdle.smartemail-mac",
    "com.superhuman.electron",
    "outlook.exe",
    "olk.exe",
    "thunderbird.exe",
];
const EMAIL_HOSTS: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "mail.proton.me",
    "app.fastmail.com",
    "mail.yahoo.com",
];
const WORK_CHAT_APPS: &[&str] = &[
    "com.tinyspeck.slackmacgap",
    "com.microsoft.teams2",
    "com.microsoft.teams",
    "slack.exe",
    "ms-teams.exe",
    "teams.exe",
];
const WORK_CHAT_HOSTS: &[&str] = &["app.slack.com", "teams.microsoft.com", "teams.live.com"];
const PERSONAL_CHAT_APPS: &[&str] = &[
    "com.apple.mobilesms",
    "net.whatsapp.whatsapp",
    "com.hnc.discord",
    "ru.keepcoder.telegram",
    "org.whispersystems.signal-desktop",
    "com.facebook.archon",
    "whatsapp.exe",
    "discord.exe",
    "telegram.exe",
    "signal.exe",
];
const PERSONAL_CHAT_HOSTS: &[&str] = &[
    "web.whatsapp.com",
    "discord.com",
    "web.telegram.org",
    "messenger.com",
    "instagram.com/direct",
];
const NOTES_APPS: &[&str] = &[
    "com.apple.notes",
    "notion.id",
    "md.obsidian",
    "com.microsoft.word",
    "com.apple.iwork.pages",
    "notion.exe",
    "obsidian.exe",
    "winword.exe",
    "onenote.exe",
];
const BROWSERS: &[&str] = &[
    "com.apple.safari",
    "com.google.chrome",
    "company.thebrowser.browser",
    "com.brave.browser",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.operasoftware.opera",
    "app.zen-browser.zen",
    "com.vivaldi.vivaldi",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "arc.exe",
    "opera.exe",
    "vivaldi.exe",
];

fn host_matches(url: &str, hosts: &[&str]) -> bool {
    let u = url.to_ascii_lowercase();
    let u = u.split("://").nth(1).unwrap_or(&u);
    hosts
        .iter()
        .any(|h| u.starts_with(h) || u.starts_with(&format!("www.{h}")))
}

/// Classifies where the text is going. `app_id` is a macOS bundle id or a
/// Windows executable name; `title` is the window title; `url` is the page
/// address when the app is a browser and the address is known.
pub fn classify(app_id: &str, title: &str, url: Option<&str>) -> AppKind {
    let id = app_id.to_ascii_lowercase();
    let is = |list: &[&str]| {
        list.iter().any(|x| {
            id == *x
                || (x.ends_with(".exe") && id.ends_with(*x))
                || (*x == "com.jetbrains" && id.starts_with(x))
        })
    };
    if is(AI_CHAT_APPS) {
        return AppKind::AiChat;
    }
    if is(CODE_APPS) || id.starts_with("com.jetbrains.") {
        return AppKind::Code;
    }
    if is(TERMINAL_APPS) {
        return AppKind::Terminal;
    }
    if is(EMAIL_APPS) {
        return AppKind::Email;
    }
    if is(WORK_CHAT_APPS) {
        return AppKind::WorkChat;
    }
    if is(PERSONAL_CHAT_APPS) {
        return AppKind::PersonalChat;
    }
    if is(NOTES_APPS) {
        return AppKind::Notes;
    }
    if is(BROWSERS) {
        if let Some(u) = url {
            if host_matches(u, AI_CHAT_HOSTS) {
                return AppKind::AiChat;
            }
            if host_matches(u, EMAIL_HOSTS) {
                return AppKind::Email;
            }
            if host_matches(u, WORK_CHAT_HOSTS) {
                return AppKind::WorkChat;
            }
            if host_matches(u, PERSONAL_CHAT_HOSTS) {
                return AppKind::PersonalChat;
            }
        }
        // Without a URL, fall back to the tab title the browser puts in the window title.
        let t = title.to_ascii_lowercase();
        let t = t
            .trim_end_matches(" - safari")
            .trim_end_matches(" - google chrome")
            .trim_end_matches(" - brave")
            .trim_end_matches(" - microsoft edge")
            .trim();
        // Chat sites put their name at the end of the tab title ("Trip ideas - Claude", "ChatGPT").
        let tail = t
            .rsplit([' ', '|', '-'])
            .find(|w| !w.is_empty())
            .unwrap_or("");
        if t.contains("chatgpt")
            || AI_CHAT_TITLES
                .iter()
                .any(|k| t == *k || (tail == *k && t.len() > k.len()))
        {
            return AppKind::AiChat;
        }
        if t.contains("gmail") || t.contains("outlook") {
            return AppKind::Email;
        }
        if t.contains("slack") {
            return AppKind::WorkChat;
        }
        return AppKind::Browser;
    }
    AppKind::Other
}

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

/// Prompt Mode: shapes cleaned dictation into a clear prompt for an AI chat app.
/// Short requests pass through untouched. Longer ones keep the speaker's own
/// words but separate the ask, the background, and the requirements.
pub fn prompt_mode(text: &str) -> String {
    let sentences = text.matches(['.', '?', '!']).count();
    if sentences < 2 || text.contains('\n') {
        return text.to_string();
    }
    let t = task::shape(text);
    let mut requirements: Vec<String> = t.constraints.clone();
    // Format wishes read better as requirements than as background.
    let mut context_parts: Vec<String> = Vec::new();
    for s in t
        .context
        .split_inclusive(['.', '?', '!'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if FORMAT_HINTS
            .iter()
            .any(|h| s.to_ascii_lowercase().contains(h))
        {
            requirements.push(s.to_string());
        } else {
            context_parts.push(s.to_string());
        }
    }
    let explicit_done: Vec<&String> = t
        .done_when
        .iter()
        .filter(|d| !d.starts_with("The change works"))
        .collect();
    for d in explicit_done {
        requirements.push(d.clone());
    }
    if t.goal.is_empty() || (requirements.is_empty() && context_parts.is_empty()) {
        return text.to_string();
    }
    let mut out = t.goal.clone();
    if !context_parts.is_empty() {
        out.push_str("\n\nContext: ");
        out.push_str(&context_parts.join(" "));
    }
    if !requirements.is_empty() {
        out.push_str("\n\nRequirements:");
        for r in requirements {
            out.push_str("\n- ");
            out.push_str(r.trim_end_matches('.'));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_apps_titles_and_urls() {
        assert_eq!(
            classify("com.openai.chat", "ChatGPT", None),
            AppKind::AiChat
        );
        assert_eq!(
            classify(
                "com.google.Chrome",
                "New chat",
                Some("https://claude.ai/new")
            ),
            AppKind::AiChat
        );
        assert_eq!(
            classify("com.apple.Safari", "ChatGPT - Safari", None),
            AppKind::AiChat
        );
        assert_eq!(
            classify(
                "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
                "Inbox - Gmail",
                None
            ),
            AppKind::Email
        );
        assert_eq!(
            classify("com.tinyspeck.slackmacgap", "Slack", None),
            AppKind::WorkChat
        );
        assert_eq!(
            classify("com.apple.MobileSMS", "Messages", None),
            AppKind::PersonalChat
        );
        assert_eq!(
            classify("com.todesktop.230313mzl4w4u92", "client.ts", None),
            AppKind::Code
        );
        assert_eq!(classify("Code.exe", "main.rs", None), AppKind::Code);
        assert_eq!(
            classify("com.apple.Terminal", "zsh", None),
            AppKind::Terminal
        );
        assert_eq!(
            classify("com.apple.Safari", "Trip ideas - Claude", None),
            AppKind::AiChat
        );
        assert_eq!(
            classify("com.apple.Safari", "The Claude Shannon biography", None),
            AppKind::Browser
        );
        assert_eq!(classify("com.example.unknown", "", None), AppKind::Other);
        assert_eq!(AppKind::Email.style_category(), StyleCategory::Email);
        assert_eq!(AppKind::AiChat.mode_label(), Some("prompt"));
    }

    #[test]
    fn prompt_mode_structures_longer_asks() {
        let out = prompt_mode(
            "I'm planning a trip to Lisbon in May. Can you suggest a three day itinerary. Keep it walkable. Put it in a table.",
        );
        assert_eq!(
            out,
            "Suggest a three day itinerary.\n\nContext: I'm planning a trip to Lisbon in May.\n\nRequirements:\n- Keep it walkable\n- Put it in a table"
        );
        assert_eq!(
            prompt_mode("What is the capital of Peru?"),
            "What is the capital of Peru?"
        );
    }
}
