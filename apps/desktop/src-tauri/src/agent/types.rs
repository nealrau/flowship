//! Agent shapes as the UI sees them (`AgentPlan`, `PlanStep`, `ActionLogEntry`
//! in apps/desktop/src/bridge/types.ts). They serialize in camelCase.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What the permission mode decided for a step (`flowship_core::permissions::Verdict`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VerdictKind {
    Run,
    Pause,
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatus {
    Pending,
    Running,
    WaitingApproval,
    Done,
    Skipped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub tool: String,
    /// "read" | "change" | "install" | "delete" | "send" | "spend" | "settings", from the catalog.
    pub risk: String,
    /// True when the permission mode pauses this step for the user's OK.
    pub needs_approval: bool,
    pub status: StepStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<VerdictKind>,
    /// Why the step runs, pauses, or is blocked, in plain words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The step's arguments: as planned, then exactly as run once filled in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlan {
    pub id: String,
    pub request: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /// What Flow says about the plan right now, in one breath: the plan, a
    /// question for the user, or the outcome. Shown always, spoken when on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    pub steps: Vec<PlanStep>,
    /// Who made the plan: the on-device model or FlowShip's built-in plans.
    pub model: String,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Denied,
    Failed,
    Undone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionLogEntry {
    pub id: String,
    pub at: String,
    pub plan_id: String,
    pub step_id: String,
    pub description: String,
    pub outcome: Outcome,
    pub undoable: bool,
    /// Set when another agent asked for this through Flow MCP, for example "Claude Code".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
}

/// Tool arguments as name and value pairs, the shape `flowship_core::agent` uses.
pub type Args = Vec<(String, String)>;

/// Watch or Ghost (D66), from settings.
pub use crate::settings::AgentExecution as Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorAction {
    /// In the bridge contract; the native runtime sends think, point, and click.
    #[allow(dead_code)]
    Move,
    Point,
    Click,
    Think,
}

/// Screen points, origin at the top-left of the main display.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Cursor {
    pub x: f64,
    pub y: f64,
    pub action: CursorAction,
    /// Flow moves the real pointer on this plan (Watch mode); the sprite follows it in lockstep.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glide: Option<Glide>,
}

/// One move of the real pointer (`CursorGlide` in bridge/types.ts; flowship_core::motion).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Glide {
    pub from_x: f64,
    pub from_y: f64,
    pub ms: f64,
    /// When it started, in milliseconds since 1970.
    pub started_at: u64,
    pub carry_x: f64,
    pub carry_y: f64,
}

/// The 'agent-visual' event (`AgentVisual` in bridge/types.ts): Flow's own
/// pixel cursor on the overlay. It never moves the user's real cursor.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentVisual {
    pub active: bool,
    pub mode: Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Cursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Rect>,
    /// Set when another agent is driving Flow through MCP; the ring's label names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The app Flow is acting in ("Safari"), for Ghost mode's indicator (idea 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// That app's bundle id (macOS) or executable (Windows), for its pixel icon.
    #[serde(rename = "appId", skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
}

impl AgentVisual {
    /// Nothing on screen.
    pub fn off(mode: Mode) -> AgentVisual {
        AgentVisual { active: false, mode, label: None, cursor: None, target: None, client: None, app: None, app_id: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shapes_match_the_bridge() {
        let step = PlanStep {
            id: "s1".into(),
            title: "Find your default browser".into(),
            detail: None,
            tool: "system.default_browser".into(),
            risk: "read".into(),
            needs_approval: false,
            status: StepStatus::WaitingApproval,
            result: Some("Safari".into()),
            verdict: None,
            reason: None,
            args: None,
        };
        let mut judged = step.clone();
        judged.verdict = Some(VerdictKind::Pause);
        judged.reason = Some("Installing software changes your Mac.".into());
        judged.args = Some(BTreeMap::from([("url".to_string(), "https://example.com".to_string())]));
        let v = serde_json::to_value(&judged).unwrap();
        assert_eq!(v["verdict"], "pause");
        assert_eq!(v["reason"], "Installing software changes your Mac.");
        assert_eq!(v["args"], json!({"url": "https://example.com"}));
        let plan =
            AgentPlan { id: "p".into(), request: "r".into(), summary: "s".into(), reasoning: None, reply: None, steps: vec![step], model: "m".into(), created_at: "2026-12-02T10:00:00.000Z".into() };
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            json!({
                "id": "p", "request": "r", "summary": "s", "model": "m", "createdAt": "2026-12-02T10:00:00.000Z",
                "steps": [{
                    "id": "s1", "title": "Find your default browser", "tool": "system.default_browser", "risk": "read",
                    "needsApproval": false, "status": "waiting-approval", "result": "Safari"
                }]
            })
        );
        let entry = ActionLogEntry { id: "e".into(), at: "t".into(), plan_id: "p".into(), step_id: "s1".into(), description: "d".into(), outcome: Outcome::Undone, undoable: false, client: None };
        assert_eq!(serde_json::to_value(&entry).unwrap(), json!({ "id": "e", "at": "t", "planId": "p", "stepId": "s1", "description": "d", "outcome": "undone", "undoable": false }));
        let from_mcp = ActionLogEntry { client: Some("Claude Code".into()), ..entry };
        assert_eq!(serde_json::to_value(&from_mcp).unwrap()["client"], "Claude Code");
        let visual = AgentVisual {
            active: true,
            mode: Mode::Ghost,
            label: Some("Open the store page".into()),
            cursor: Some(Cursor { x: 10.0, y: 20.5, action: CursorAction::Point, glide: None }),
            target: Some(Rect { x: 0.0, y: 25.0, width: 800.0, height: 600.0 }),
            client: None,
            app: Some("Safari".into()),
            app_id: Some("com.apple.Safari".into()),
        };
        assert_eq!(
            serde_json::to_value(&visual).unwrap(),
            json!({
                "active": true, "mode": "ghost", "label": "Open the store page",
                "cursor": { "x": 10.0, "y": 20.5, "action": "point" },
                "target": { "x": 0.0, "y": 25.0, "width": 800.0, "height": 600.0 },
                "app": "Safari", "appId": "com.apple.Safari"
            })
        );
        let off = AgentVisual::off(Mode::Watch);
        assert_eq!(serde_json::to_value(&off).unwrap(), json!({ "active": false, "mode": "watch" }));
        let mcp = AgentVisual { client: Some("Codex".into()), ..off };
        assert_eq!(serde_json::to_value(&mcp).unwrap()["client"], "Codex");
    }
}
