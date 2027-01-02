//! AI activity is supplied exclusively by lifecycle callbacks. No transcript access.
mod api;
mod codex_index;
mod insights;
pub(super) mod recovery;
pub(super) mod tasks;
use super::*;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::Listener;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Tool {
    Codex,
    Claude,
    Gemini,
    Antigravity,
    Copilot,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Gemini => "Gemini CLI",
            Self::Antigravity => "Antigravity",
            Self::Copilot => "VS Code Copilot",
        }
    }
}
pub(super) fn client_dirs(home: &Path) -> [PathBuf; 5] {
    let folder = |var: &str, default: &str| {
        // Isolated tests must never discover real client configuration through the environment.
        (!cfg!(test))
            .then(|| std::env::var_os(var))
            .flatten()
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(default))
    };
    [
        folder("CODEX_HOME", ".codex"),
        folder("CLAUDE_CONFIG_DIR", ".claude"),
        home.join(".gemini"),
        home.join(".gemini"),
        folder("COPILOT_HOME", ".copilot"),
    ]
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Action {
    Session,
    End,
    Begin,
    Model,
    Response,
    RequestError,
    Compact,
    Compacted,
    RequestCancelled,
    Wait,
    Tool,
    ToolEnd,
    Agent,
    AgentEnd,
    Background,
    Stop,
    Cancel,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Event {
    tool: Tool,
    action: Action,
    session: String,
    turn: String,
    child: bool,
    cwd: Option<PathBuf>,
    at: i64,
    usage: Option<[u64; 3]>,
    command: Option<insights::Command>,
    call: Option<u64>,
    success: Option<bool>,
    issue: Option<api::Issue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply: Option<Reply>,
}

// Only the live completion notification receives this field. Keep it out of
// task snapshots, checkpoints and debug formatting, even on a failed send.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
struct Reply(String);

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[reply omitted]")
    }
}

impl Reply {
    fn excerpt(raw: &str) -> Option<Self> {
        // 768 Unicode scalars occupy at most 3072 bytes in the 8 KiB frame
        // after removing controls that JSON would escape as six bytes.
        let mut chars = raw
            .trim()
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'));
        let mut text: String = chars.by_ref().take(768).collect();
        if text.trim().is_empty() {
            return None;
        }
        if chars.next().is_some() {
            text.pop();
            text.push('…');
        }
        Some(Self(text))
    }
}
fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
fn identifier(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 160
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
    })
}
pub(super) fn parse(index: usize, bytes: &[u8]) -> Option<Event> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let tool = *[
        self::Tool::Codex,
        self::Tool::Claude,
        self::Tool::Gemini,
        self::Tool::Antigravity,
        self::Tool::Copilot,
    ]
    .get(index)?;
    let name = v["hook_event_name"]
        .as_str()
        .or_else(|| v["hookEventName"].as_str())?;
    if !super::hooks::EVENTS[index].contains(&name) {
        return None;
    }
    let agy = tool == self::Tool::Antigravity;
    let session = identifier(&v[if agy { "conversationId" } else { "session_id" }])?;
    let root = if agy {
        identifier(&v["rootConversationId"]).unwrap_or(session)
    } else {
        session
    };
    let normalized = if tool == self::Tool::Codex {
        uuid::Uuid::parse_str(root)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| root.to_owned())
    } else {
        root.to_owned()
    };
    let agent = identifier(&v["agent_id"]);
    let child = if agy {
        root != session
    } else {
        agent.is_some() && !matches!(name, "SubagentStart" | "SubagentStop")
    };
    use Action::*;
    let action = match name {
        "SessionStart" => Session,
        "SessionEnd" => End,
        "BeforeAgent" | "UserPromptSubmit" => Begin,
        "PreInvocation" | "PreModelRequest" | "BeforeModel" => Model,
        "PostModelRequest" if v["status"] == "failed" => RequestError,
        "PostModelRequest" if v["status"] == "cancelled" => RequestCancelled,
        "PostInvocation" | "PostModelRequest" => Response,
        "PreCompact" | "PreCompress" => Compact,
        "PostCompact" => Compacted,
        "PermissionRequest" => Wait,
        "Notification" if v["notification_type"] == "ToolPermission" => Wait,
        "PermissionDenied" | "PostToolUseFailure" | "PostToolUse" | "AfterTool" => ToolEnd,
        "PreToolUse" | "BeforeTool" => Tool,
        "SubagentStart" => Agent,
        "SubagentStop" => AgentEnd,
        "StopFailure" => Failed,
        "Interrupt" => Cancel,
        "Stop" if agy => match v["terminationReason"].as_str() {
            Some(
                "ERROR"
                | "MAX_INVOCATIONS"
                | "MAX_FORCED_INVOCATIONS"
                | "MAX_TOKEN_BUDGET_EXCEEDED",
            ) => Failed,
            Some("USER_CANCELED") => Cancel,
            _ if v["fullyIdle"] == false => Background,
            Some("NO_TOOL_CALL" | "TERMINAL_STEP_TYPE" | "INJECTED_RESPONSE") => Stop,
            _ => End,
        },
        "AfterAgent" if v["error"].as_str().is_some_and(|s| !s.is_empty()) => Failed,
        "AfterAgent" | "Stop" => Stop,
        _ => return None,
    };
    let cwd = v["cwd"]
        .as_str()
        .or_else(|| v["workspacePaths"][0].as_str())
        .filter(|p| {
            p.len() <= 1024 && p.as_bytes().get(1) == Some(&b':') && Path::new(p).is_absolute()
        })
        .map(PathBuf::from);
    let usage = if name == "PostModelRequest" {
        &v["token_usage"]
    } else {
        &Value::Null
    };
    let cached = usage["cached_input_tokens"].as_u64().unwrap_or_default();
    let tokens = usage["input_tokens"]
        .as_u64()
        .zip(usage["output_tokens"].as_u64())
        .filter(|(i, _)| cached <= *i)
        .map(|(i, o)| [i - cached, o, cached]);
    let command = matches!(action, Tool | ToolEnd).then(|| insights::classify_tool(&v));
    let call = if name == "PostModelRequest" {
        identifier(&v["request_id"]).or_else(|| identifier(&v["response_id"]))
    } else {
        identifier(&v["tool_use_id"]).or_else(|| identifier(&v["toolCall"]["id"]))
    }
    .map(hash);
    let success = if matches!(name, "PermissionDenied" | "PostToolUseFailure")
        || v["error"].as_str().is_some_and(|s| !s.is_empty())
        || v["tool_response"]["is_error"] == true
    {
        Some(false)
    } else if let Some(code) = v["tool_response"]["exit_code"].as_i64() {
        Some(code == 0)
    } else if action == ToolEnd
        && (v["tool_response"]["is_error"] == false || agy && v["error"] == "")
    {
        Some(true)
    } else {
        None
    };
    Some(Event {
        tool,
        action,
        session: normalized,
        turn: identifier(&v["turn_id"]).unwrap_or_default().to_owned(),
        child,
        cwd,
        at: chrono::Utc::now().timestamp_millis(),
        usage: tokens,
        command,
        call,
        success,
        issue: matches!(action, RequestError | Failed).then(|| api::issue(&v)),
        reply: if tool == self::Tool::Codex && action == Stop && !child {
            v["last_assistant_message"]
                .as_str()
                .or_else(|| v["lastAssistantMessage"].as_str())
                .and_then(Reply::excerpt)
        } else {
            None
        },
    })
}
static READY: AtomicBool = AtomicBool::new(false);
pub(super) fn ready(value: bool) {
    READY.store(value, Ordering::Release);
}
pub(super) fn start(app: AppHandle) {
    let mut changes = app.state::<AppState>().config.subscribe();
    let handle = app.clone();
    app.listen("island:tasks-sync", move |_| tasks::replay(&handle));
    tauri::async_runtime::spawn(async move {
        let mut disabled = false;
        loop {
            let cfg = app.state::<AppState>().config.snapshot().overlay;
            if !cfg.desktop {
                if !disabled {
                    recovery::disable();
                    tasks::clear(&app);
                    disabled = true;
                }
                if changes.recv().await.is_err() && crate::app::is_shutting_down() {
                    return;
                }
                continue;
            }
            disabled = false;
            let (tx, mut rx) = tokio::sync::mpsc::channel(128);
            let mut tracker = tasks::Tracker::default();
            tracker.configure(&cfg);
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            let receiver = async {
                loop {
                    if let Err(e) = super::hooks::receive(tx.clone()).await {
                        ready(false);
                        tracing::warn!(?e, "island event pipe unavailable");
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            };
            tokio::pin!(receiver);
            loop {
                tokio::select! {
                    _=&mut receiver=>break,
                    _=changes.recv()=>{
                        let cfg=app.state::<AppState>().config.snapshot().overlay;
                        if !cfg.desktop {break;}
                        tracker.configure(&cfg);
                    },
                    Some(event)=rx.recv()=>{
                        let cfg=app.state::<AppState>().config.snapshot().overlay;
                        if !cfg.desktop {break;}
                        let Some(event)=event else {
                            tracker.configure(&cfg);
                            tracker.restore();
                            tracker.publish(&app);
                            continue;
                        };
                        let completed=tracker.ingest(event);
                        tracker.publish(&app);
                        if let Some(notice)=completed{let _=notice.send(&app);}
                    },
                    _=tick.tick()=>{
                        let cfg=app.state::<AppState>().config.snapshot().overlay;
                        tracker.maintain(&app,cfg.island_options.get("idleAlert").map(String::as_str)!=Some("0"));
                    },
                }
                if crate::app::is_shutting_down() {
                    return;
                }
            }
            ready(false);
        }
    });
}
