//! The agents that asked to use Flow, keyed by the name their MCP handshake
//! gives (`claude-code`), with the user's answer. Kept in the database's
//! key-value table so an answer lasts; `McpClient` in bridge/types.ts.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Asked and waiting for the user's answer.
    Waiting,
    Allowed,
    Denied,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClient {
    /// The client's MCP name, such as "claude-code".
    pub id: String,
    /// What the user sees, such as "Claude Code".
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub status: Status,
    pub first_seen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
    /// Actions it ran through Flow.
    #[serde(default)]
    pub actions: u64,
}

/// At most this many clients are remembered; the oldest answers go first.
const MAX_CLIENTS: usize = 50;

#[derive(Default)]
pub struct Clients {
    list: Vec<McpClient>,
}

impl Clients {
    pub fn load(json: Option<&str>) -> Clients {
        let list = json.and_then(|j| serde_json::from_str::<Vec<McpClient>>(j).ok()).unwrap_or_default();
        // A question nobody answered before FlowShip quit is asked again next time.
        Clients { list: list.into_iter().filter(|c| c.status != Status::Waiting).collect() }
    }

    pub fn to_json(&self) -> String {
        let kept: Vec<&McpClient> = self.list.iter().filter(|c| c.status != Status::Waiting).collect();
        serde_json::to_string(&kept).unwrap_or_else(|_| "[]".into())
    }

    pub fn list(&self) -> Vec<McpClient> {
        self.list.clone()
    }

    pub fn get(&self, id: &str) -> Option<&McpClient> {
        self.list.iter().find(|c| c.id == id)
    }

    /// Marks a client as asking. Returns the entry to show.
    pub fn ask(&mut self, id: &str, name: &str, version: &str, now: &str) -> McpClient {
        match self.list.iter_mut().find(|c| c.id == id) {
            Some(c) => {
                c.status = Status::Waiting;
                c.name = name.to_string();
                c.last_seen = Some(now.to_string());
                c.clone()
            }
            None => {
                let c = McpClient {
                    id: id.to_string(),
                    name: name.to_string(),
                    version: (!version.is_empty()).then(|| version.to_string()),
                    status: Status::Waiting,
                    first_seen: now.to_string(),
                    last_seen: None,
                    actions: 0,
                };
                self.list.insert(0, c.clone());
                self.list.truncate(MAX_CLIENTS);
                c
            }
        }
    }

    /// The user's answer. None when there is no such client.
    pub fn answer(&mut self, id: &str, allow: bool, now: &str) -> Option<McpClient> {
        let c = self.list.iter_mut().find(|c| c.id == id)?;
        c.status = if allow { Status::Allowed } else { Status::Denied };
        c.last_seen = Some(now.to_string());
        Some(c.clone())
    }

    pub fn forget(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|c| c.id != id);
        self.list.len() != before
    }

    /// Counts an action and notes when the client was last active.
    pub fn used(&mut self, id: &str, acted: bool, now: &str) -> Option<McpClient> {
        let c = self.list.iter_mut().find(|c| c.id == id)?;
        c.last_seen = Some(now.to_string());
        if acted {
            c.actions += 1;
        }
        Some(c.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_last_and_unanswered_questions_do_not() {
        let mut c = Clients::default();
        let asked = c.ask("claude-code", "Claude Code", "2.1.0", "t1");
        assert_eq!((asked.status, asked.version.as_deref(), asked.first_seen.as_str()), (Status::Waiting, Some("2.1.0"), "t1"));
        assert_eq!(serde_json::to_value(&asked).unwrap()["status"], "waiting");
        let json = c.to_json();
        assert!(Clients::load(Some(&json)).list().is_empty(), "a pending question is not stored");
        assert_eq!(c.answer("claude-code", true, "t2").unwrap().status, Status::Allowed);
        assert_eq!(c.used("claude-code", true, "t3").unwrap().actions, 1);
        let back = Clients::load(Some(&c.to_json()));
        let saved = back.get("claude-code").unwrap();
        assert_eq!((saved.status, saved.actions, saved.last_seen.as_deref()), (Status::Allowed, 1, Some("t3")));
        assert!(c.answer("nobody", true, "t").is_none());
        assert!(c.forget("claude-code") && c.list().is_empty());
        assert!(Clients::load(Some("not json")).list().is_empty());
        let shape = serde_json::to_value(saved).unwrap();
        assert_eq!(shape["firstSeen"], "t1");
        assert_eq!(shape["name"], "Claude Code");
    }
}
