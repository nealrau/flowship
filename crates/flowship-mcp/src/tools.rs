//! The tool catalogue: names, titles, factual descriptions, JSON Schemas for
//! arguments and results, and annotations. FlowShip receives tool names and
//! arguments unchanged, so this file is also the contract for the app side;
//! docs/mcp-protocol.md lists the result shapes with examples.
//!
//! Descriptions say what a tool does, what it takes and returns, when it can
//! wait for the user's OK, and what it refuses. They do not tell the model how
//! to behave (directory policy), and they use snake_case argument names.

use crate::brand::fill;
use crate::schema;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub struct ToolDef {
    pub name: &'static str,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub open_world: bool,
}

impl ToolDef {
    /// The MCP `Tool` object for tools/list (the same in every supported era).
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input_schema,
            "outputSchema": self.output_schema,
            "annotations": {
                "title": self.title,
                "readOnlyHint": self.read_only,
                "destructiveHint": self.destructive,
                "idempotentHint": self.idempotent,
                "openWorldHint": self.open_world,
            }
        })
    }
}

/// Every tool, in the order tools/list returns them.
pub fn catalogue() -> &'static [ToolDef] {
    static TOOLS: OnceLock<Vec<ToolDef>> = OnceLock::new();
    TOOLS.get_or_init(build)
}

pub fn find(name: &str) -> Option<&'static ToolDef> {
    catalogue().iter().chain(setup_tools()).find(|t| t.name == name)
}

/// The tools/list array.
pub fn list_json() -> Value {
    list_json_with(false)
}

/// The tools/list array; with `setup`, the first-time setup tools come last.
/// They are listed only while FlowShip's interview is not complete.
pub fn list_json_with(setup: bool) -> Value {
    let setup_tools: &[ToolDef] = if setup { setup_tools() } else { &[] };
    Value::Array(catalogue().iter().chain(setup_tools).map(ToolDef::to_json).collect())
}

/// The setup tools (idea 13): they relay the first-time interview's questions
/// and answers, so a client such as Claude or Codex can run it with the user.
pub fn setup_tools() -> &'static [ToolDef] {
    static TOOLS: OnceLock<Vec<ToolDef>> = OnceLock::new();
    TOOLS.get_or_init(build_setup)
}

/// True for the setup tools' names.
pub fn is_setup_tool(name: &str) -> bool {
    setup_tools().iter().any(|t| t.name == name)
}

/// What the server tells a client while the interview is not complete.
pub fn setup_instructions() -> String {
    fill(
        "{app}'s first-time setup is not finished. If the user wants to finish it here, call \
         setup_next, ask them its question in plain words, and send what they say with \
         setup_answer (setup_skip if they would rather skip it). Repeat until setup_next says \
         setup is complete. A permission question opens a System Settings pane; the user grants \
         it themselves.",
    )
}

/// The server `instructions`: short, factual, with the core in the first 512 characters.
pub fn instructions() -> String {
    fill(
        "{flow} lets this client use the Mac through the {app} app, which acts with its own macOS \
         permissions, shows {flow}'s cursor, applies the user's permission mode, and logs every \
         action. screen and find return element ids; press, type, set_value, scroll, point, and \
         look accept them, and ids expire when the window changes. An action can wait up to two \
         minutes for the user's OK in {app}; spending money always waits. Password fields are \
         refused in every mode. When {app} is not running or \"Let other agents use {flow}\" is \
         off, every tool returns an error that says so.",
    )
}

/// Checks arguments against the tool's input schema and the rules a schema
/// cannot express. The error is written for the model to correct its call.
pub fn check_arguments(tool: &ToolDef, args: &Value) -> Result<(), String> {
    schema::validate(&tool.input_schema, args)?;
    let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
    let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    match tool.name {
        "find" if !has("text") && !has("role") => Err("find needs text, role, or both.".into()),
        "point" => match (has("element"), has("x"), has("y")) {
            (true, false, false) | (false, true, true) => Ok(()),
            (true, _, _) => Err("point takes an element id or x and y, not both.".into()),
            _ => Err("point needs an element id, or both x and y.".into()),
        },
        "open" => {
            let given = ["app", "url", "settings"].iter().filter(|k| has(k)).count();
            if given != 1 {
                return Err("open takes exactly one of app, url, or settings.".into());
            }
            let url = text("url");
            if has("url") && !has_scheme(url) {
                return Err(format!("url needs a scheme, such as https://{}.", url.trim_start_matches('/')));
            }
            Ok(())
        }
        "key" => {
            let keys = text("keys");
            if keys.trim().is_empty() || keys.chars().any(|c| c.is_control()) {
                return Err("keys must name a key or shortcut, such as return or cmd+s.".into());
            }
            Ok(())
        }
        "menu" => {
            let blank = args.get("path").and_then(Value::as_array).is_some_and(|p| p.iter().any(|t| t.as_str().is_some_and(|s| s.trim().is_empty())));
            if blank {
                return Err("Each menu title in path must have text.".into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn has_scheme(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) && !rest.is_empty()
}

/* ---------------------------------------------------------------- schemas */

fn frame() -> Value {
    json!({
        "type": "array",
        "items": {"type": "number"},
        "minItems": 4,
        "maxItems": 4,
        "description": "[x, y, width, height] in screen points; the origin is the top left of the main display."
    })
}

fn app_ref() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "bundle_id": {"type": "string"},
            "pid": {"type": "integer"}
        },
        "required": ["name"]
    })
}

fn window_ref() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "frame": frame()
        }
    })
}

fn element() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Opaque element id; it expires when the window changes."},
            "role": {"type": "string", "description": "Role such as button, link, text field, checkbox, menu item, or row."},
            "label": {"type": "string", "description": "Title, description, or placeholder, truncated."},
            "value": {"type": "string", "description": "Current value, truncated. Never present for password fields."},
            "frame": frame(),
            "enabled": {"type": "boolean"},
            "focused": {"type": "boolean"},
            "actions": {"type": "array", "items": {"type": "string"}, "description": "Actions press, set_value, type, and scroll accept for this element."},
            "depth": {"type": "integer", "minimum": 0, "description": "Nesting level in the outline; 0 is the window."}
        },
        "required": ["id", "role", "frame", "enabled", "actions"]
    })
}

fn verdict() -> Value {
    json!({
        "type": "object",
        "description": "How the user's permission mode treated this action.",
        "properties": {
            "decision": {"type": "string", "enum": ["run", "pause", "block"]},
            "reason": {"type": "string"},
            "answer": {"type": "string", "enum": ["approved", "denied"]}
        },
        "required": ["decision", "reason"]
    })
}

/// Result of an acting tool: a sentence saying what happened, plus extras.
fn action_result(extra: Value) -> Value {
    let mut props = json!({
        "message": {"type": "string", "description": "What happened, in one sentence."},
        "screen_changed": {"type": "boolean", "description": "True when element ids from before this action have expired."},
        "changes": {"type": "string", "description": "What changed on screen after the action, line by line (+ added, - removed), or the new screen when much changed."},
        "verdict": verdict()
    });
    if let (Some(p), Value::Object(more)) = (props.as_object_mut(), extra) {
        p.extend(more);
    }
    json!({"type": "object", "properties": props, "required": ["message"]})
}

fn app_arg(what: &str) -> Value {
    json!({
        "type": "string",
        "minLength": 1,
        "maxLength": 200,
        "description": format!("App name or bundle id {what}, such as \"Safari\" or \"com.apple.mail\".")
    })
}

fn element_arg(what: &str) -> Value {
    json!({
        "type": "string",
        "minLength": 1,
        "maxLength": 100,
        "description": format!("Element id from screen or find{what}.")
    })
}

fn input(properties: Value, required: &[&str]) -> Value {
    let mut s = json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false
    });
    if !required.is_empty() {
        s["required"] = json!(required);
    }
    s
}

/* -------------------------------------------------------------- catalogue */

#[allow(clippy::too_many_lines)]
fn build() -> Vec<ToolDef> {
    // read_only, destructive, idempotent, open_world
    type Hints = (bool, bool, bool, bool);
    const READ: Hints = (true, false, true, false);
    let tool = |name: &'static str, title: &str, description: &str, input_schema: Value, output_schema: Value, (read_only, destructive, idempotent, open_world): Hints| ToolDef {
        name,
        title: fill(title),
        description: fill(description),
        input_schema,
        output_schema,
        read_only,
        destructive,
        idempotent,
        open_world,
    };

    vec![
        tool(
            "status",
            "{flow} status",
            "Reports whether {app} is running with \"Let other agents use {flow}\" on, whether \
             this client is allowed, which macOS permissions {app} has (Accessibility for reading \
             and acting, Screen Recording for look), the user's permission mode (manual, auto, \
             rogue, or custom), whether {flow} works in Watch mode (apps come forward and a ring \
             marks the screen) or Ghost mode (in the background), and whether {flow}'s voice is \
             on. It never waits for approval.",
            input(json!({}), &[]),
            json!({
                "type": "object",
                "properties": {
                    "version": {"type": "string", "description": "FlowShip's version."},
                    "enabled": {"type": "boolean", "description": "\"Let other agents use Flow\" is on."},
                    "client": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "approval": {"type": "string", "enum": ["approved", "ask", "denied"]}
                        },
                        "required": ["name", "approval"]
                    },
                    "permissions": {
                        "type": "object",
                        "properties": {
                            "accessibility": {"type": "boolean"},
                            "screen_recording": {"type": "boolean"}
                        },
                        "required": ["accessibility", "screen_recording"]
                    },
                    "permission_mode": {"type": "string", "enum": ["manual", "auto", "rogue", "custom"]},
                    "execution_mode": {"type": "string", "enum": ["watch", "ghost"]},
                    "voice": {"type": "boolean"},
                    "front_app": app_ref(),
                    "verdict": verdict()
                },
                "required": ["enabled", "permissions", "permission_mode", "execution_mode"]
            }),
            READ,
        ),
        tool(
            "screen",
            "Read the screen",
            "Reads the front window, or the front window of the named app (for a browser, the tab \
             in front), as text the way a screen reader would: headings (#), paragraphs with math \
             written out (3x + 5 = 20, 6/8, 2^3 + √(16)), status lines such as \"status: Correct!\", \
             and every control with an id in brackets, such as [e3-12] button \"Submit answer\", \
             with its value and state. press, type, set_value, scroll, point, and look take these \
             ids; ids expire when the window changes. Images and drawings are marked, so look can \
             show them. format \"elements\" returns the element list with frames instead. \
             Password field contents are never included.",
            input(
                json!({
                    "app": app_arg("to read instead of the front app"),
                    "format": {
                        "type": "string", "enum": ["text", "elements"], "default": "text",
                        "description": "text (default): the window as readable text with ids. elements: one entry per element with its frame."
                    },
                    "more": {
                        "type": "boolean", "default": false,
                        "description": "text: read a longer part of a long page."
                    },
                    "max_elements": {
                        "type": "integer", "minimum": 1, "maximum": 1000, "default": 200,
                        "description": "elements: most elements to return, in outline order. Default 200."
                    }
                }),
                &[],
            ),
            json!({
                "type": "object",
                "properties": {
                    "app": app_ref(),
                    "window": window_ref(),
                    "focused": {"type": "string", "description": "Id of the focused element."},
                    "elements": {"type": "array", "items": element()},
                    "total": {"type": "integer", "minimum": 0, "description": "Elements in the window before max_elements applied."},
                    "truncated": {"type": "boolean"},
                    "text": {"type": "string", "description": "format text: the window as readable text, with element ids."},
                    "note": {"type": "string", "description": "format text: what was left out of a long page."},
                    "verdict": verdict()
                },
                "required": ["app", "elements", "truncated"]
            }),
            READ,
        ),
        tool(
            "find",
            "Find elements",
            "Searches the front window, or the named app's front window, for elements whose \
             label, value, or description contains the text, optionally limited to a role such \
             as button, link, text field, checkbox, or menu item. Returns matching elements in \
             the same form as screen, with ids that expire when the window changes. Needs text, \
             role, or both.",
            input(
                json!({
                    "text": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Text to look for, ignoring case."},
                    "role": {"type": "string", "minLength": 1, "maxLength": 50, "description": "Role to match, such as button, link, text field, checkbox, menu item, or row."},
                    "app": app_arg("to search instead of the front app"),
                    "max_results": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20, "description": "Most matches to return. Default 20."}
                }),
                &[],
            ),
            json!({
                "type": "object",
                "properties": {
                    "app": app_ref(),
                    "matches": {"type": "array", "items": element()},
                    "truncated": {"type": "boolean"},
                    "verdict": verdict()
                },
                "required": ["matches"]
            }),
            READ,
        ),
        tool(
            "press",
            "Press an element",
            "Presses an element by its id from screen or find, as a click on it would, without \
             moving the user's pointer. The optional action picks another accessibility action \
             the element lists, such as show_menu or increment. Depending on the user's \
             permission mode, presses that send, delete, quit, sign out, accept, allow, or change \
             settings wait for the user's OK in {app} for up to two minutes; presses that spend \
             money or install software always wait. Returns an error with the reason when the \
             user declines or {app} refuses the press.",
            input(
                json!({
                    "element": element_arg(""),
                    "action": {
                        "type": "string",
                        "enum": ["press", "show_menu", "increment", "decrement", "confirm", "cancel", "pick", "raise", "focus"],
                        "default": "press",
                        "description": "Accessibility action to perform; it must be one the element lists. Default press. focus puts the keyboard focus in the element; in Ghost mode only a text field takes it, and key, type without an element, and menu commands that edit go only to the text field you focused or typed into by its id. Any other menu command runs only when the window in front in that app is one you typed into or opened with File > New, or when the command is for the whole app (About, Settings, File > New). Help menu items and File > Open bring something forward and are refused in Ghost mode. A field that already holds text Flow did not write is the person's: they are asked first, and you are told only their answer."
                    }
                }),
                &["element"],
            ),
            action_result(json!({})),
            (false, true, false, true),
        ),
        tool(
            "type",
            "Type text",
            "Inserts text into the focused element, or into the given element after focusing \
             it, using {app}'s dictation insertion. It does not press Return. Password fields, \
             other secret fields, password apps, and terminals are refused in every permission \
             mode. Text with a line break in a chat app can wait for the user's OK.",
            input(
                json!({
                    "text": {"type": "string", "minLength": 1, "maxLength": 20000, "description": "Text to insert."},
                    "element": element_arg(" to focus first; without it, the text goes to the focused element")
                }),
                &["text"],
            ),
            action_result(json!({
                "method": {"type": "string", "enum": ["paste", "accessibility", "keys"], "description": "How FlowShip inserted the text."}
            })),
            (false, true, false, true),
        ),
        tool(
            "set_value",
            "Set a value",
            "Sets an element's value directly: replaces the text of a field, moves a slider or \
             stepper, picks a pop-up item by title, or sets a checkbox with \"true\" or \"false\". \
             Secure fields and terminals are refused in every mode. Changes in System Settings \
             can wait for the user's OK.",
            input(
                json!({
                    "element": element_arg(""),
                    "value": {
                        "type": "string", "maxLength": 20000,
                        "description": "New value: text for a field, a number for a slider or stepper, an item title for a pop-up, \"true\" or \"false\" for a checkbox."
                    }
                }),
                &["element", "value"],
            ),
            action_result(json!({})),
            (false, true, true, true),
        ),
        tool(
            "key",
            "Press keys",
            "Presses a key or keyboard shortcut in the front app, or in the named app, such as \
             return, escape, tab, down, cmd+s, or cmd+shift+t. Modifiers are cmd, shift, option, \
             ctrl, and fn; several shortcuts separated by spaces are pressed in order. Shortcuts \
             that quit, log out, delete, or send (for example cmd+q, cmd+delete, cmd+return) can \
             wait for the user's OK. Typing keys into a password field, and Return or paste in a \
             terminal, are refused.",
            input(
                json!({
                    "keys": {"type": "string", "minLength": 1, "maxLength": 100, "description": "A key or shortcut such as \"return\" or \"cmd+s\"; several are separated by spaces."},
                    "repeat": {"type": "integer", "minimum": 1, "maximum": 50, "default": 1, "description": "How many times to press it. Default 1."},
                    "app": app_arg("to send the keys to instead of the front app")
                }),
                &["keys"],
            ),
            action_result(json!({})),
            (false, true, false, true),
        ),
        tool(
            "scroll",
            "Scroll",
            "Scrolls a scroll area, list, or web area by element id, or the front window's main \
             scroll area when no element is given. Newly visible elements appear in the next \
             screen result.",
            input(
                json!({
                    "direction": {"type": "string", "enum": ["up", "down", "left", "right"]},
                    "element": element_arg(" of a scroll area, list, or web area"),
                    "amount": {"type": "integer", "minimum": 1, "maximum": 100, "default": 5, "description": "Scroll steps, each about one line of text. Default 5."}
                }),
                &["direction"],
            ),
            action_result(json!({})),
            (false, false, false, false),
        ),
        tool(
            "menu",
            "Choose a menu command",
            "Chooses a menu bar command by its path from the menu bar down, such as \
             [\"File\", \"Export...\"] or [\"View\", \"Show Sidebar\"], in the front app or the \
             named app. Matching ignores case, and three dots match the ellipsis character. \
             Commands that delete, send, quit, or sign out can wait for the user's OK; commands \
             that spend money or install software always wait.",
            input(
                json!({
                    "path": {
                        "type": "array",
                        "items": {"type": "string", "minLength": 1, "maxLength": 200},
                        "minItems": 1,
                        "maxItems": 8,
                        "description": "Menu titles from the menu bar down, such as [\"File\", \"Export...\"]."
                    },
                    "app": app_arg("whose menu bar to use instead of the front app's")
                }),
                &["path"],
            ),
            action_result(json!({})),
            (false, true, false, true),
        ),
        tool(
            "open",
            "Open an app, page, or setting",
            "Opens an app by name or bundle id, a web address in the default browser (or a URL \
             in the app that handles its scheme), or a System Settings pane such as \
             accessibility, screen recording, wifi, bluetooth, displays, sound, notifications, or \
             keyboard. Takes exactly one of app, url, or settings. In Watch mode the app comes \
             forward; in Ghost mode it opens in the background where macOS allows.",
            input(
                json!({
                    "app": app_arg("to open"),
                    "url": {"type": "string", "minLength": 1, "maxLength": 4000, "description": "Address with its scheme, such as https://example.com."},
                    "settings": {"type": "string", "minLength": 1, "maxLength": 100, "description": "System Settings pane, such as accessibility, screen recording, microphone, wifi, bluetooth, displays, sound, notifications, keyboard, or privacy."}
                }),
                &[],
            ),
            action_result(json!({"app": app_ref()})),
            (false, false, false, true),
        ),
        tool(
            "tabs",
            "Browser tabs",
            "Lists the tabs of a browser (Safari, Chrome, Arc, and others) in every window, or, \
             with show, brings up the tab whose title contains those words and reads it. Use it \
             to find a tab the user already has open instead of opening a new one.",
            input(
                json!({
                    "app": app_arg("whose tabs to list, such as \"Safari\""),
                    "show": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Words from the title of the tab to bring up."}
                }),
                &["app"],
            ),
            json!({
                "type": "object",
                "properties": {
                    "app": app_ref(),
                    "tabs": {"type": "array", "items": {"type": "object", "properties": {
                        "title": {"type": "string"},
                        "window": {"type": "string"},
                        "selected": {"type": "boolean"}
                    }, "required": ["title", "window", "selected"]}},
                    "message": {"type": "string"},
                    "text": {"type": "string", "description": "With show: the tab, read as text."},
                    "verdict": verdict()
                },
                "required": ["app"]
            }),
            (false, false, true, false),
        ),
        tool(
            "look",
            "Look at the screen",
            "Captures the front window, the named app's front window, or one element as an image \
             and runs on-device text recognition on it. Returns the image plus the recognized \
             text with frames in screen points. Needs Screen Recording permission for {app}, \
             which status reports. An image costs more context than the outline from screen.",
            input(
                json!({
                    "app": app_arg("whose front window to capture instead of the front app's"),
                    "element": element_arg(" to capture instead of the whole window"),
                    "ocr": {"type": "boolean", "default": true, "description": "Run on-device text recognition. Default true."}
                }),
                &[],
            ),
            json!({
                "type": "object",
                "properties": {
                    "app": app_ref(),
                    "window": window_ref(),
                    "frame": frame(),
                    "image": {
                        "type": "object",
                        "properties": {
                            "mime_type": {"type": "string", "enum": ["image/png", "image/jpeg", "image/webp", "image/gif"]},
                            "width": {"type": "integer", "minimum": 1},
                            "height": {"type": "integer", "minimum": 1}
                        },
                        "required": ["mime_type", "width", "height"]
                    },
                    "ocr": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string"},
                                "frame": frame(),
                                "confidence": {"type": "number", "minimum": 0, "maximum": 1}
                            },
                            "required": ["text", "frame"]
                        }
                    },
                    "verdict": verdict()
                },
                "required": ["frame", "image"]
            }),
            READ,
        ),
        tool(
            "point",
            "Point with {flow}'s cursor",
            "Moves {flow}'s cursor to an element by id, or to a screen point given in points, \
             and shows a short caption beside it; {app} also speaks the caption when its voice is \
             on. Nothing is clicked and the user's pointer does not move, so it shows the user \
             where a control is without acting on it.",
            input(
                json!({
                    "element": element_arg(" to point at"),
                    "x": {"type": "number", "description": "Screen x in points, used with y when there is no element."},
                    "y": {"type": "number", "description": "Screen y in points, used with x when there is no element."},
                    "caption": {"type": "string", "maxLength": 200, "description": "Short caption shown beside the cursor."}
                }),
                &[],
            ),
            action_result(json!({"spoken": {"type": "boolean"}})),
            (false, false, true, false),
        ),
        tool(
            "say",
            "Say something",
            "Shows a short plain-text message in {flow}'s bubble and speaks it aloud when {app}'s \
             voice is on. Nothing on the Mac changes.",
            input(
                json!({
                    "text": {"type": "string", "minLength": 1, "maxLength": 1000, "description": "Message to show and speak, in plain text."}
                }),
                &["text"],
            ),
            action_result(json!({"spoken": {"type": "boolean"}})),
            (false, false, false, false),
        ),
        tool(
            "log",
            "Recent actions",
            "Lists this client's recent actions through {flow}, newest first: what ran, what \
             waited for the user's OK and the answer, and what {app} refused and why.",
            input(
                json!({
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20, "description": "Most entries to return. Default 20."}
                }),
                &[],
            ),
            json!({
                "type": "object",
                "properties": {
                    "entries": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "time": {"type": "string", "description": "RFC 3339 time."},
                                "client": {"type": "string"},
                                "tool": {"type": "string"},
                                "summary": {"type": "string"},
                                "decision": {"type": "string", "enum": ["run", "pause", "block"]},
                                "answer": {"type": "string", "enum": ["approved", "denied"]},
                                "outcome": {"type": "string", "enum": ["done", "failed", "denied", "blocked", "cancelled", "timeout"]},
                                "reason": {"type": "string"}
                            },
                            "required": ["time", "tool", "summary", "outcome"]
                        }
                    },
                    "verdict": verdict()
                },
                "required": ["entries"]
            }),
            READ,
        ),
    ]
}

fn question() -> Value {
    json!({
        "type": ["object", "null"],
        "description": "A setup question, or null when there is none.",
        "properties": {
            "id": {"type": "string", "description": "Pass this to setup_answer or setup_skip."},
            "prompt": {"type": "string", "description": "The question, as the user should hear it."},
            "hint": {"type": "string", "description": "A short note on what the answer is used for."},
            "kind": {"type": "string", "enum": ["text", "choice", "permission"], "description": "text: any answer. choice: one of choices. permission: the user grants it in System Settings."},
            "choices": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["id", "prompt", "kind"]
    })
}

fn build_setup() -> Vec<ToolDef> {
    let tool = |name: &'static str, title: &str, description: &str, input_schema: Value, output_schema: Value, (read_only, destructive, idempotent, open_world): (bool, bool, bool, bool)| ToolDef {
        name,
        title: fill(title),
        description: fill(description),
        input_schema,
        output_schema,
        read_only,
        destructive,
        idempotent,
        open_world,
    };
    let id_arg = json!({"type": "string", "minLength": 1, "maxLength": 100, "description": "The question id from setup_next."});
    vec![
        tool(
            "setup_next",
            "Next setup question",
            "Returns the next question of {app}'s first-time setup, and which questions are \
             answered and remaining, and the state of the macOS permissions it needs. Present \
             only while the setup is not finished. The first use waits until the user allows \
             this client in {app}. A question of kind permission cannot be \
             answered by a client: setup_answer opens the right System Settings pane and reports \
             the state, and the user grants it.",
            input(json!({}), &[]),
            json!({
                "type": "object",
                "properties": {
                    "complete": {"type": "boolean", "description": "True when the setup is finished."},
                    "question": question(),
                    "answered": {"type": "array", "items": {"type": "string"}},
                    "remaining": {"type": "array", "items": {"type": "string"}},
                    "permissions": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": {"type": "string"},
                                "state": {"type": "string"},
                                "required": {"type": "boolean"}
                            },
                            "required": ["kind", "state"]
                        }
                    }
                },
                "required": ["complete"]
            }),
            (true, false, true, false),
        ),
        tool(
            "setup_answer",
            "Answer a setup question",
            "Saves the user's answer to one setup question in {app} and returns what {app} heard \
             and the next question. The answer changes {app}'s own settings and what {flow} knows \
             about the user, as the in-app setup does. The first use waits until the user allows \
             this client in {app}.",
            input(
                json!({
                    "id": id_arg,
                    "answer": {"type": "string", "minLength": 1, "maxLength": 2000, "description": "What the user said, in their words. For a choice question, one of its choices."}
                }),
                &["id", "answer"],
            ),
            setup_step_result(),
            (false, false, true, false),
        ),
        tool(
            "setup_skip",
            "Skip a setup question",
            "Skips one setup question in {app} (the user can answer it later in {app}) and \
             returns the next question. The first use waits until the user allows this client in \
             {app}.",
            input(json!({ "id": id_arg }), &["id"]),
            setup_step_result(),
            (false, false, true, false),
        ),
    ]
}

fn setup_step_result() -> Value {
    json!({
        "type": "object",
        "properties": {
            "said_back": {"type": "string", "description": "What the app understood, in a sentence."},
            "complete": {"type": "boolean", "description": "True when this was the last question."},
            "next": question()
        },
        "required": ["complete"]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_schema_is_supported_by_the_validator() {
        for t in catalogue().iter().chain(setup_tools()) {
            schema::check(&t.input_schema).unwrap_or_else(|e| panic!("{} input: {e}", t.name));
            schema::check(&t.output_schema).unwrap_or_else(|e| panic!("{} output: {e}", t.name));
        }
    }

    #[test]
    fn extra_argument_rules() {
        let check = |tool: &str, args: Value| check_arguments(find(tool).unwrap(), &args);
        assert!(check("find", json!({})).is_err());
        assert!(check("find", json!({"role": "button"})).is_ok());
        assert!(check("point", json!({"element": "e1"})).is_ok());
        assert!(check("point", json!({"x": 1, "y": 2})).is_ok());
        assert!(check("point", json!({"x": 1})).is_err());
        assert!(check("point", json!({"element": "e1", "x": 1, "y": 2})).is_err());
        assert!(check("open", json!({"url": "https://example.com"})).is_ok());
        assert!(check("open", json!({"url": "mailto:a@example.com"})).is_ok());
        assert_eq!(check("open", json!({"url": "example.com"})).unwrap_err(), "url needs a scheme, such as https://example.com.");
        assert!(check("open", json!({"app": "Notes", "url": "https://x.y"})).is_err());
        assert!(check("open", json!({})).is_err());
        assert!(check("key", json!({"keys": "  "})).is_err());
        assert!(check("key", json!({"keys": "cmd+s"})).is_ok());
        assert!(check("menu", json!({"path": ["File", " "]})).is_err());
        assert!(check("menu", json!({"path": ["File", "Export..."]})).is_ok());
    }
}
