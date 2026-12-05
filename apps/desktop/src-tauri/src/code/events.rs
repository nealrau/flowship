//! Code session events as the UI sees them: the 'code-event' payload's
//! `event` (`CodeEvent` in apps/desktop/src/bridge/types.ts).

use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Every input token, cached or not.
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens read from the provider's prompt cache (part of `input_tokens`; they cost far less).
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_read_tokens: u64,
    /// Input tokens written to the prompt cache (part of `input_tokens`).
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_write_tokens: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
    }
}

impl Usage {
    #[cfg(test)]
    pub fn new(input_tokens: u64, output_tokens: u64) -> Usage {
        Usage { input_tokens, output_tokens, ..Usage::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CodeEvent {
    AssistantText {
        text: String,
    },
    ToolRequest {
        id: String,
        tool: String,
        summary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        diff: Option<String>,
        /// "read" runs on its own; "change" waits for the user's answer.
        risk: String,
    },
    ToolResult {
        id: String,
        ok: bool,
        output: String,
    },
    Done {
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    Error {
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_match_the_bridge() {
        let request = CodeEvent::ToolRequest {
            id: "r1".into(),
            tool: "run_command".into(),
            summary: "Run a command in the project".into(),
            command: Some("npm test".into()),
            path: None,
            diff: None,
            risk: "change".into(),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({"kind": "tool-request", "id": "r1", "tool": "run_command", "summary": "Run a command in the project", "command": "npm test", "risk": "change"})
        );
        assert_eq!(serde_json::to_value(CodeEvent::AssistantText { text: "Hi".into() }).unwrap(), json!({"kind": "assistant-text", "text": "Hi"}));
        assert_eq!(
            serde_json::to_value(CodeEvent::ToolResult { id: "r1".into(), ok: false, output: "Denied by you.".into() }).unwrap(),
            json!({"kind": "tool-result", "id": "r1", "ok": false, "output": "Denied by you."})
        );
        let usage = Usage::new(1840, 212);
        assert_eq!(serde_json::to_value(CodeEvent::Done { usage: Some(usage) }).unwrap(), json!({"kind": "done", "usage": {"inputTokens": 1840, "outputTokens": 212}}));
        let cached = Usage { cache_read_tokens: 1500, cache_write_tokens: 200, ..usage };
        assert_eq!(
            serde_json::to_value(CodeEvent::Done { usage: Some(cached) }).unwrap(),
            json!({"kind": "done", "usage": {"inputTokens": 1840, "outputTokens": 212, "cacheReadTokens": 1500, "cacheWriteTokens": 200}})
        );
        assert_eq!(serde_json::to_value(CodeEvent::Done { usage: None }).unwrap(), json!({"kind": "done"}));
        assert_eq!(serde_json::to_value(CodeEvent::Error { message: "x".into() }).unwrap(), json!({"kind": "error", "message": "x"}));
    }
}
