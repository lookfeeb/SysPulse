//! Keep only derived, bounded session metadata. File names remain on the native side.
use super::*;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    used: f64,
    reset: Option<i64>,
    minutes: Option<i64>,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    #[serde(flatten)]
    info: insights::Info,
    id: String,
    source: &'static str,
    state: &'static str,
    updated: i64,
    elapsed: Option<i64>,
    quota: Vec<Window>,
    quota_at: i64,
    #[serde(skip)]
    turn: String,
    #[serde(skip)]
    route: Option<(String, String)>,
}
static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());
const HOUR: i64 = 3600000;

fn route(root: &Path, file: &Path, tool: Tool) -> Option<(String, String)> {
    let key = file.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
    let (source, id) = match tool {
        Tool::Codex => {
            let stem = file.file_stem()?.to_str()?;
            let id = uuid::Uuid::parse_str(stem.get(stem.len().checked_sub(36)?..)?).ok()?;
            ("codex", id.to_string())
        }
        Tool::Claude => ("claude", key),
        Tool::Gemini => ("gemini", key),
        Tool::Antigravity => {
            let id = uuid::Uuid::parse_str(key.split('/').next()?).ok()?;
            match root.parent()?.file_name()?.to_str()? {
                "antigravity-ide" => ("antigravity-ide", format!("brain/{id}")),
                "antigravity" => ("antigravity", format!("conversations/{id}.pb")),
                _ => return None,
            }
        }
    };
    Some((source.into(), id))
}

fn window(value: &Value) -> Option<Window> {
    let used = value["used_percent"].as_f64()?;
    if !(0.0..=100.0).contains(&used) {
        return None;
    }
    Some(Window {
        used,
        reset: value["resets_at"]
            .as_i64()
            .filter(|s| (1..253402300800).contains(s))
            .map(|s| s * 1000),
        minutes: value["window_minutes"].as_i64().filter(|n| *n > 0),
    })
}

fn phase(tool: Tool, v: &Value) -> Option<&'static str> {
    if tool.completion(v).is_some() {
        return Some("done");
    }
    let kind = v["type"].as_str()?;
    match tool {
        Tool::Codex if kind == "event_msg" => match v["payload"]["type"].as_str()? {
            "task_started" => Some("start"),
            "exec_approval_request"
            | "apply_patch_approval_request"
            | "request_permissions"
            | "request_user_input" => Some("waiting"),
            "exec_command_begin" | "exec_command_end" | "agent_message" | "patch_apply_begin" => {
                Some("running")
            }
            "item_completed" => None,
            _ if tool.thought_detail(v).is_some() => Some("running"),
            "turn_aborted" => Some("stopped"),
            "error" | "task_failed" => Some("failed"),
            _ => None,
        },
        Tool::Codex if kind == "response_item" => match v["payload"]["type"].as_str()? {
            "function_call"
                if matches!(
                    v["payload"]["name"].as_str(),
                    Some("request_user_input" | "request_permissions")
                ) =>
            {
                Some("waiting")
            }
            "function_call"
            | "function_call_output"
            | "custom_tool_call"
            | "custom_tool_call_output" => Some("running"),
            "item_completed" => None,
            _ if tool.thought_detail(v).is_some() => Some("running"),
            _ => None,
        },
        Tool::Claude if v["isSidechain"] != true => match kind {
            "assistant" if v["isApiErrorMessage"] == true => Some("failed"),
            "assistant"
                if v["message"]["content"].as_array().is_some_and(|a| {
                    a.iter()
                        .any(|p| p["type"] == "tool_use" && p["name"] == "AskUserQuestion")
                }) =>
            {
                Some("waiting")
            }
            "assistant"
                if v["message"]["stop_reason"] == "tool_use"
                    || tool.thought_detail(v).is_some() =>
            {
                Some("running")
            }
            "user"
                if v["message"]["content"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|p| p["type"] == "tool_result")) =>
            {
                Some("running")
            }
            "user" if v["isMeta"] != true => Some("start"),
            "permission_request" => Some("waiting"),
            _ => None,
        },
        Tool::Gemini => match kind {
            "user" => Some("start"),
            "error" => Some("failed"),
            "gemini"
                if v["toolCalls"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|p| p["status"] == "awaiting_approval")) =>
            {
                Some("waiting")
            }
            "gemini" if v["toolCalls"].as_array().is_some_and(|a| !a.is_empty()) => Some("running"),
            "gemini" if tool.thought_detail(v).is_some() => Some("running"),
            _ => None,
        },
        Tool::Antigravity => match (kind, v["status"].as_str()) {
            ("USER_INPUT", _) => Some("start"),
            (_, Some("WAITING_FOR_USER" | "AWAITING_APPROVAL")) => Some("waiting"),
            ("PLANNER_RESPONSE", Some("ERROR" | "FAILED")) => Some("failed"),
            ("PLANNER_RESPONSE", Some("RUNNING" | "IN_PROGRESS")) => Some("running"),
            ("PLANNER_RESPONSE", _)
                if v["tool_calls"].as_array().is_some_and(|a| !a.is_empty()) =>
            {
                Some("running")
            }
            _ => None,
        },
        _ => None,
    }
}

impl Task {
    fn new(tool: Tool) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            source: tool.name(),
            info: Default::default(),
            state: "unknown",
            updated: 0,
            elapsed: None,
            quota: vec![],
            quota_at: 0,
            turn: String::new(),
            route: None,
        }
    }
    fn apply(&mut self, tool: Tool, v: &Value, now: i64) {
        let Some(at) = v["timestamp"]
            .as_str()
            .or_else(|| v["created_at"].as_str())
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.timestamp_millis())
            .filter(|t| (now - 24 * HOUR..=now + 5000).contains(t))
        else {
            return;
        };
        let payload = &v["payload"];
        if tool == Tool::Codex
            && v["type"] == "event_msg"
            && payload["type"] == "token_count"
            && at > self.quota_at
        {
            let q = &payload["rate_limits"];
            let windows: Vec<_> = ["primary", "secondary"]
                .iter()
                .filter_map(|k| window(&q[*k]))
                .collect();
            if !windows.is_empty() {
                self.quota = windows;
                self.quota_at = at;
            }
        }
        let event = phase(tool, v);
        let turn = payload["turn_id"].as_str().unwrap_or_default();
        if !turn.is_empty() && !self.turn.is_empty() {
            let duplicate_start = event == Some("start") && turn == self.turn;
            let other_turn = event != Some("start") && turn != self.turn;
            let late_activity = matches!(self.state, "done" | "failed" | "stopped")
                && matches!(event, Some("running" | "waiting"));
            if duplicate_start || other_turn || late_activity {
                return;
            }
        }
        let new_turn = event == Some("start") && !turn.is_empty() && turn != self.turn;
        if at >= self.updated && (new_turn || !(event == Some("start") && at == self.updated)) {
            self.info.observe(tool, v, at, event);
        }
        let Some(state) = event else { return };
        if at < self.updated
            || (!new_turn && at == self.updated && (self.state == state || state == "start"))
        {
            return;
        }
        if state == "start" || (self.turn.is_empty() && !turn.is_empty()) {
            self.turn = turn.to_owned();
        }
        if state == "start" {
            self.elapsed = Some(0);
            self.state = "running";
        } else {
            if matches!(self.state, "done" | "failed" | "stopped") && state == "running" {
                self.elapsed = None;
            }
            if self.state == "running" {
                self.elapsed = self.elapsed.map(|ms| ms + at - self.updated);
            }
            self.state = state;
        }
        self.updated = at;
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    items: HashMap<PathBuf, Task>,
    dirty: bool,
}
impl Tracker {
    pub(super) fn ingest(
        &mut self,
        root: &Path,
        path: &Path,
        tool: Tool,
        rows: &[Value],
        now: i64,
        since: i64,
    ) -> Option<String> {
        let old = self.items.get(path);
        let mut task = old.cloned().unwrap_or_else(|| Task::new(tool));
        if task.info.cwd.is_none() && tool == Tool::Codex {
            let mut line = String::new();
            use std::io::BufRead;
            if let Ok(file) = File::open(path) {
                let _ = std::io::BufReader::new(file.take(65536)).read_line(&mut line);
                if let Ok(meta) = serde_json::from_str::<Value>(&line) {
                    if meta["type"] == "session_meta" {
                        task.info.observe(tool, &meta, 0, None);
                    }
                }
            }
        }
        for v in rows {
            task.apply(tool, v, now);
        }
        if task.updated.max(task.quota_at) < since {
            return None;
        }
        if old.is_none() {
            task.route = route(root, path, tool);
        }
        let id = task.id.clone();
        if old != Some(&task) {
            self.items.insert(path.to_owned(), task);
            self.dirty = true;
        }
        Some(id)
    }

    pub(super) fn publish(&mut self, app: &AppHandle, heartbeat: bool) {
        if !self.dirty && !heartbeat {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        self.items
            .retain(|_, t| t.updated.max(t.quota_at) > now - 24 * HOUR);
        let mut snapshot: Vec<_> = self.items.values().cloned().collect();
        snapshot.sort_by_key(|t| {
            let active = matches!(t.state, "waiting" | "running") && now - t.updated < 900_000;
            (!active, std::cmp::Reverse(t.updated.max(t.quota_at)))
        });
        if snapshot.len() > 32 {
            snapshot.truncate(32);
            self.items
                .retain(|_, t| snapshot.iter().any(|s| s.id == t.id));
        }
        let mut cache = TASKS.lock().unwrap_or_else(|e| e.into_inner());
        if self.dirty || !snapshot.is_empty() || !cache.is_empty() {
            cache.clone_from(&snapshot);
            drop(cache);
            crate::ipc::commands::window_cmd::screens::broadcast(app, "island:tasks", &snapshot);
            let _ = app.emit_to(active_overlay_label(), "island:tasks", snapshot);
        }
        self.dirty = false;
    }
}

pub(in crate::ipc::commands::island_cmd) fn active() -> bool {
    let now = chrono::Utc::now().timestamp_millis();
    TASKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|t| {
            matches!(t.state, "waiting" | "running")
                && (0..900_000).contains(&now.saturating_sub(t.updated))
        })
}

pub(super) fn clear() {
    TASKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub(in crate::ipc::commands::island_cmd) fn open(
    app: &AppHandle,
    source: &str,
    id: &str,
    only_tool: bool,
) -> Result<String, AppError> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop || !cfg.coding_notifications {
        return Err(AppError::Invalid("编程提醒未开启".into()));
    }
    let route = TASKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|t| t.source == source && t.id == id)
        .and_then(|t| t.route.clone());
    if let Some((client, key)) = route.filter(|_| !only_tool) {
        if client == "codex" {
            use tauri_plugin_opener::OpenerExt;
            if app
                .opener()
                .open_url(format!("codex://threads/{key}"), None::<&str>)
                .is_ok()
            {
                return Ok("session".into());
            }
        } else {
            super::super::super::window_cmd::open_config_window(app)?;
            app.emit_to("config", "island:session", (client, key, source))?;
            return Ok("library".into());
        }
    }
    let exe = match source {
        "Codex" => "codex.exe",
        "Claude Code" => "claude.exe",
        "Gemini CLI" => "gemini.exe",
        "Antigravity" => "antigravity.exe",
        _ => return Err(AppError::Invalid("未知工具".into())),
    };
    super::super::tray_apps::activate(app, exe, false)?;
    Ok("tool".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn project_and_live_phases_reach_the_same_task_snapshot() {
        let mut tracker = Tracker::default();
        let path = Path::new("project/rollout-test.jsonl");
        let now = chrono::Utc::now().timestamp_millis();
        let mut session = None;
        for (step, (kind, payload, expected)) in [
            (
                "event_msg",
                json!({"type":"task_started","cwd":r"C:\private\Sysora"}),
                Some("分析中"),
            ),
            (
                "response_item",
                json!({"type":"reasoning","content":"private"}),
                Some("推理中"),
            ),
            (
                "event_msg",
                json!({"type":"item_started","item":{"type":"Thinking"}}),
                Some("思考中"),
            ),
            (
                "event_msg",
                json!({"type":"agent_reasoning","text":"private"}),
                Some("推理中"),
            ),
            (
                "response_item",
                json!({"type":"thinking","text":"private"}),
                Some("思考中"),
            ),
            ("event_msg", json!({"type":"task_complete"}), None),
        ]
        .into_iter()
        .enumerate()
        {
            let at = now - 5000 + step as i64 * 1000;
            let row = json!({"timestamp":chrono::DateTime::from_timestamp_millis(at).unwrap().to_rfc3339(),
                "type":kind, "payload":payload});
            let id = tracker
                .ingest(
                    Path::new("project"),
                    path,
                    Tool::Codex,
                    &[row],
                    now,
                    now - 6000,
                )
                .unwrap();
            assert_eq!(session.get_or_insert(id.clone()), &id);
            let task = serde_json::to_value(&tracker.items[path]).unwrap();
            assert_eq!(task["project"], "Sysora");
            assert_eq!(task["detail"].as_str(), expected);
            assert_eq!(
                task["state"],
                if expected.is_some() {
                    "running"
                } else {
                    "done"
                }
            );
            assert_eq!(task["updated"], at);
            assert!(!task.to_string().contains("private"));
        }
    }
    #[test]
    fn late_activity_cannot_reopen_a_finished_turn() {
        let now = chrono::Utc::now().timestamp_millis();
        for end in ["task_complete", "task_failed", "turn_aborted"] {
            let mut task = Task::new(Tool::Codex);
            let row = |kind: &str, turn: &str, step| {
                json!({
                    "timestamp":chrono::DateTime::from_timestamp_millis(now-1000+step).unwrap().to_rfc3339(),
                    "type":"event_msg","payload":{"type":kind,"turn_id":turn}
                })
            };
            task.apply(Tool::Codex, &row("task_started", "a", 0_i64), now);
            task.apply(Tool::Codex, &row(end, "a", 1), now);
            let finished = task.clone();
            for kind in ["agent_reasoning", "exec_command_end", "request_user_input"] {
                task.apply(Tool::Codex, &row(kind, "a", 2), now);
                assert_eq!(task, finished);
            }
            task.apply(Tool::Codex, &row("task_started", "b", 3), now);
            assert_eq!(task.state, "running");
        }
    }
    #[test]
    fn clock_pauses_and_rejects_out_of_order_events() {
        let mut task = Task::new(Tool::Codex);
        let now = chrono::Utc::now().timestamp_millis();
        for (sec, kind) in [
            (0, "task_started"),
            (2, "request_user_input"),
            (6, "exec_command_begin"),
            (7, "task_complete"),
            (1, "error"),
            (7, "task_complete"),
        ] {
            task.apply(Tool::Codex,&json!({"timestamp":chrono::DateTime::from_timestamp_millis(now-10000+sec*1000).unwrap().to_rfc3339(),
            "type":"event_msg","payload":{"type":kind}}),now);
        }
        assert_eq!(task.state, "done");
        assert_eq!(task.elapsed, Some(3000));
    }
    #[test]
    fn thought_events_drive_running_state_without_overriding_approvals() {
        for (tool, row) in [
            (
                Tool::Claude,
                json!({"type":"assistant","message":{"content":[{"type":"redacted_thinking"}]}}),
            ),
            (Tool::Gemini, json!({"type":"gemini","thoughts":[{}]})),
            (
                Tool::Codex,
                json!({"type":"event_msg","payload":{"type":"item_started","item":{"type":"Thinking"}}}),
            ),
        ] {
            assert_eq!(phase(tool, &row), Some("running"));
            assert_eq!(tool.thought_detail(&row), Some("思考中"));
        }
        let waiting =
            json!({"type":"gemini","thoughts":[{}],"toolCalls":[{"status":"awaiting_approval"}]});
        assert_eq!(phase(Tool::Gemini, &waiting), Some("waiting"));
        let end = json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Reasoning"}}});
        assert_eq!(phase(Tool::Codex, &end), None);
    }
    #[test]
    fn quota_bounds_and_client_signals() {
        for name in ["request_permissions", "request_user_input"] {
            assert_eq!(
                phase(
                    Tool::Codex,
                    &json!({"type":"response_item","payload":{"type":"function_call","name":name}})
                ),
                Some("waiting")
            );
        }
        assert!(window(&json!({"used_percent":105})).is_none());
        assert_eq!(
            window(&json!({"used_percent":0,"resets_at":1700000000}))
                .unwrap()
                .reset,
            Some(1700000000000)
        );
        assert_eq!(
            phase(
                Tool::Claude,
                &json!({"type":"assistant","isApiErrorMessage":true})
            ),
            Some("failed")
        );
        assert_eq!(
            phase(
                Tool::Claude,
                &json!({"type":"user","message":{"content":[{"type":"tool_result"}]}})
            ),
            Some("running")
        );
        assert_eq!(
            phase(
                Tool::Gemini,
                &json!({"type":"gemini","toolCalls":[{"status":"awaiting_approval"}]})
            ),
            Some("waiting")
        );
        assert_eq!(
            phase(Tool::Antigravity, &json!({"type":"USER_INPUT"})),
            Some("start")
        );
    }
    #[test]
    fn separate_sessions_and_no_log_text_in_payload() {
        let now = chrono::Utc::now().timestamp_millis();
        let mut tracker = Tracker::default();
        let row = json!({"timestamp":chrono::Utc::now().to_rfc3339(),"type":"user","content":"private input"});
        for name in ["proj/a.jsonl", "proj/b.jsonl"] {
            tracker.ingest(
                Path::new("proj"),
                Path::new(name),
                Tool::Claude,
                std::slice::from_ref(&row),
                now,
                now - 100,
            );
        }
        let items = tracker.items.values().collect::<Vec<_>>();
        assert_ne!(items[0].id, items[1].id);
        let data = serde_json::to_string(&items).unwrap();
        assert!(!data.contains("private") && !data.contains("jsonl"));
    }
}

pub(in crate::ipc::commands::island_cmd) fn git(
    id: &str,
) -> Option<(String, String, u32, u32, u32, Option<u32>)> {
    let cwd = TASKS
        .lock()
        .ok()?
        .iter()
        .find(|t| t.id == id)?
        .info
        .cwd
        .clone()?;
    git_status(&cwd)
}
fn git_status(cwd: &Path) -> Option<(String, String, u32, u32, u32, Option<u32>)> {
    let cwd = cwd.ancestors().find(|p| p.join(".git").exists())?;
    let name = cwd.file_name()?.to_str()?.to_string();
    let git = std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute() && !dir.starts_with(cwd))
        .map(|dir| dir.join("git.exe"))
        .find(|file| file.is_file())?;
    let mut cmd = std::process::Command::new(git);
    cmd.current_dir(cwd)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--ignore-submodules=all",
            "--no-renames",
            "-uall",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    let bytes = super::super::process::capture(&mut cmd, Duration::from_secs(4), 4 * 1024 * 1024)?;
    let (mut branch, mut files, mut staged, mut pending, mut ahead) =
        (String::new(), 0, 0, 0, None);
    for line in String::from_utf8_lossy(&bytes).split('\0') {
        if let Some(head) = line.strip_prefix("# branch.head ") {
            branch = head.to_owned();
        } else if let Some(ab) = line.strip_prefix("# branch.ab +") {
            ahead = ab.split_whitespace().next()?.parse().ok();
        } else if line.starts_with("? ") {
            files += 1;
            pending += 1
        } else if line.starts_with("1 ") || line.starts_with("u ") {
            files += 1;
            let xy = line.as_bytes();
            staged += u32::from(xy.get(2) != Some(&b'.') && !line.starts_with("u "));
            pending += u32::from(xy.get(3) != Some(&b'.'));
        }
    }
    Some((name, branch, files, staged, pending, ahead))
}

#[test]
#[ignore = "requires Git and a local checkout"]
fn live_git_status() {
    let (_, branch, files, staged, worktree, ahead) =
        git_status(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(!branch.is_empty());
    assert!(files >= staged && files >= worktree);
    println!(
        "files={files} staged={staged} worktree={worktree} upstream={}",
        ahead.is_some()
    );
}
