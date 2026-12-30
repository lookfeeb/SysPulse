//! Monitor changed files only. Never send prompts or replies to the overlay.
pub(super) mod tasks;
use super::*;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Codex,
    Claude,
    Gemini,
    Antigravity,
}
impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Gemini => "Gemini CLI",
            Self::Antigravity => "Antigravity",
        }
    }

    fn accepts(self, path: &Path) -> bool {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match self {
            Self::Codex => name.starts_with("rollout-") && name.ends_with(".jsonl"),
            Self::Claude => {
                name.ends_with(".jsonl")
                    && !name.starts_with("agent-")
                    && path.components().count() == 2
            }
            Self::Gemini => {
                path.parent().is_some_and(|p| p.ends_with("chats"))
                    && (name.ends_with(".jsonl") || name.ends_with(".json"))
            }
            Self::Antigravity => {
                path.ends_with(".system_generated/logs/transcript.jsonl")
                    || (name == "transcript.jsonl" && path.components().count() == 2)
            }
        }
    }

    fn completion(self, v: &Value) -> Option<i64> {
        let kind = v.get("type")?.as_str()?;
        let has_calls = |key: &str| v[key].as_array().is_some_and(|items| !items.is_empty());
        let complete = match self {
            Self::Codex => kind == "event_msg" && v["payload"]["type"] == "task_complete",
            Self::Claude => {
                kind == "assistant"
                    && v["message"]["stop_reason"] == "end_turn"
                    && v["isSidechain"] != true
                    && v["isApiErrorMessage"] != true
            }
            Self::Gemini => {
                kind == "gemini"
                    && !has_calls("toolCalls")
                    && !has_calls("tool_calls")
                    && (v["content"].as_str().is_some_and(|s| !s.trim().is_empty())
                        || v["content"].as_array().is_some_and(|parts| {
                            !parts.iter().any(|p| p.get("functionCall").is_some())
                                && parts.iter().any(|p| {
                                    p["text"].as_str().is_some_and(|s| !s.trim().is_empty())
                                })
                        }))
            }
            Self::Antigravity => {
                kind == "PLANNER_RESPONSE"
                    && v["status"] == "DONE"
                    && v["source"] == "MODEL"
                    && !has_calls("tool_calls")
                    && v["content"].as_str().is_some_and(|s| !s.trim().is_empty())
            }
        };
        if !complete {
            return None;
        }
        let time = v
            .get("timestamp")
            .or_else(|| v.get("created_at"))?
            .as_str()?;
        Some(
            chrono::DateTime::parse_from_rfc3339(time)
                .ok()?
                .timestamp_millis(),
        )
    }
}

fn records(path: &Path) -> Option<Vec<Value>> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let json = path.extension()?.to_str()? == "json";
    let limit = if json { 4 * 1024 * 1024 } else { 256 * 1024 };
    if json && len > limit {
        return None;
    }
    f.seek(SeekFrom::Start(len.saturating_sub(limit))).ok()?;
    let mut bytes = Vec::new();
    f.take(limit).read_to_end(&mut bytes).ok()?;
    if json {
        let mut v: Value = serde_json::from_slice(&bytes).ok()?;
        let rows = v["messages"].as_array_mut()?;
        return Some(rows.split_off(rows.len().saturating_sub(256)));
    }
    let mut rows: Vec<Value> = bytes
        .rsplit(|c| *c == b'\n')
        .filter(|line| !line.is_empty())
        .take(256)
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect();
    rows.reverse();
    Some(rows)
}

#[cfg(test)]
fn latest(path: &Path, tool: Tool) -> Option<i64> {
    completion(&records(path)?, tool)
}

fn completion(rows: &[Value], tool: Tool) -> Option<i64> {
    for v in rows.iter().rev().take(12) {
        if let Some(time) = tool.completion(v) {
            return Some(time);
        }
        // Gemini CLI appends a timestamp-only patch after the reply.
        // Never look past another message or a patch that changes its contents.
        if tool == Tool::Gemini
            && v.as_object().is_some_and(|row| row.len() == 1)
            && v["$set"]
                .as_object()
                .is_some_and(|patch| patch.len() == 1 && v["$set"]["lastUpdated"].is_string())
        {
            continue;
        }
        if !matches!(
            v["type"].as_str(),
            Some(
                "event_msg"
                    | "turn_context"
                    | "summary"
                    | "system"
                    | "file-history-snapshot"
                    | "last-prompt"
                    | "queue-operation"
            )
        ) || matches!(
            v["payload"]["type"].as_str(),
            Some("task_started" | "error" | "turn_aborted" | "task_failed")
        ) {
            break;
        }
    }
    None
}

pub(super) fn client_dirs(home: &Path) -> [PathBuf; 3] {
    let folder = |var: &str, default: &str| {
        std::env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(default))
    };
    [
        folder("CODEX_HOME", ".codex"),
        folder("CLAUDE_CONFIG_DIR", ".claude"),
        home.join(".gemini"),
    ]
}

fn roots(home: &Path) -> Vec<(PathBuf, Tool)> {
    let [codex, claude, gemini] = client_dirs(home);
    let mut paths = vec![
        (codex.join("sessions"), Tool::Codex),
        (claude.join("projects"), Tool::Claude),
        (gemini.join("tmp"), Tool::Gemini),
    ];
    for folder in ["antigravity", "antigravity-cli", "antigravity-ide"] {
        paths.push((gemini.join(folder).join("brain"), Tool::Antigravity));
    }
    paths
}

struct SessionWatch {
    tasks: tasks::Tracker,
    links: Vec<Option<String>>,
    watcher: RecommendedWatcher,
    events: mpsc::Receiver<PathBuf>,
    watched: HashSet<PathBuf>,
    pending: HashMap<PathBuf, Instant>,
    last: HashMap<PathBuf, i64>,
    since: i64,
    roots: Vec<(PathBuf, Tool)>,
}

impl SessionWatch {
    fn new(home: &Path) -> notify::Result<Self> {
        Self::with_roots(roots(home))
    }

    fn with_roots(roots: Vec<(PathBuf, Tool)>) -> notify::Result<Self> {
        let (tx, events) = mpsc::sync_channel(512);
        let paths = roots.clone();
        let watcher = notify::recommended_watcher(move |e: notify::Result<Event>| {
            if let Ok(event) = e {
                if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                    for path in event.paths {
                        if paths.iter().any(|(root, tool)| {
                            path.strip_prefix(root).is_ok_and(|p| tool.accepts(p))
                        }) {
                            let _ = tx.try_send(path);
                        }
                    }
                }
            }
        })?;
        Ok(Self {
            tasks: tasks::Tracker::default(),
            links: vec![],
            watcher,
            events,
            watched: HashSet::new(),
            pending: HashMap::new(),
            last: HashMap::new(),
            since: chrono::Utc::now().timestamp_millis(),
            roots,
        })
    }

    fn refresh(&mut self) {
        for (root, _) in &self.roots {
            if !root.is_dir() {
                if self.watched.remove(root) {
                    let _ = self.watcher.unwatch(root);
                }
            } else if !self.watched.contains(root)
                && self.watcher.watch(root, RecursiveMode::Recursive).is_ok()
            {
                self.watched.insert(root.clone());
            }
        }
    }

    fn collect(&mut self) -> Vec<Tool> {
        self.links.clear();
        for path in self.events.try_iter().take(512) {
            self.pending.entry(path).or_insert_with(Instant::now);
        }
        let mut notices = vec![];
        let now = chrono::Utc::now().timestamp_millis();
        self.last.retain(|_, time| *time >= now - 120_000);
        self.pending.retain(|path, changed| {
            if changed.elapsed() < Duration::from_millis(400) {
                return true;
            }
            let Some((root, tool)) = self.roots.iter().find(|(root, _)| path.starts_with(root))
            else {
                return false;
            };
            let Some(rows) = records(path) else {
                return false;
            };
            let link = self.tasks.ingest(root, path, *tool, &rows, now, self.since);
            let Some(time) = completion(&rows, *tool) else {
                return false;
            };
            if time >= self.since
                && (now - 90_000..=now + 5000).contains(&time)
                && self.last.get(path).map_or(true, |last| *last < time)
            {
                self.last.insert(path.clone(), time);
                notices.push(*tool);
                self.links.push(link);
            }
            false
        });
        notices
    }
}

pub(super) fn start(app: AppHandle) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    std::thread::spawn(move || {
        let mut session = None;
        let mut tick = 0;
        let mut signals = vec![];
        let mut last = HashMap::<&str, Instant>::new();
        let mut pending = Vec::<(&str, Instant)>::new();
        while !crate::app::is_shutting_down() {
            let cfg = app.state::<AppState>().config.snapshot().overlay;
            if cfg.desktop && cfg.coding_notifications {
                if cfg.coding_hooks {
                    if signals.is_empty() {
                        signals = super::hooks::Signal::listen();
                    }
                } else {
                    signals.clear();
                }
                for name in signals.iter().filter_map(|s| s.take()) {
                    if !last
                        .get(name)
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
                    {
                        pending.push((name, Instant::now()));
                    }
                }
                if session.is_none() && tick == 0 {
                    match SessionWatch::new(&home) {
                        Ok(w) => session = Some(w),
                        Err(err) => tracing::warn!(?err, "coding notification watcher unavailable"),
                    }
                }
                if let Some(w) = &mut session {
                    if tick == 0 {
                        w.refresh();
                    }
                    let finished = w.collect();
                    w.tasks.publish(&app, tick == 0);
                    for (tool, link) in finished.into_iter().zip(w.links.drain(..)) {
                        let name = tool.name();
                        if let Some(i) = pending.iter().position(|(n, _)| *n == name) {
                            pending.remove(i);
                        }
                        last.insert(name, Instant::now());
                        let mut notice = Notice::coding(name);
                        notice.session = link;
                        let _ = notice.send(&app);
                    }
                }
                pending.retain(|(name, start)| {
                    if start.elapsed() < Duration::from_millis(1800) {
                        return true;
                    }
                    let _ = Notice::coding(name).send(&app);
                    false
                });
                tick = (tick + 1) % 20;
            } else {
                last.clear();
                pending.clear();
                if session.is_some() {
                    tasks::clear();
                }
                signals.clear();
                session = None;
                tick = 0;
            }
            std::thread::sleep(Duration::from_millis(if session.is_some() {
                300
            } else {
                1000
            }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_final_events() {
        for (tool, mut event) in [
            (
                Tool::Codex,
                json!({"type":"event_msg","payload":{"type":"task_complete"}}),
            ),
            (
                Tool::Claude,
                json!({"type":"assistant","message":{"stop_reason":"end_turn"}}),
            ),
            (Tool::Gemini, json!({"type":"gemini","content":"done"})),
            (
                Tool::Antigravity,
                json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","content":"done"}),
            ),
        ] {
            event["timestamp"] = json!("2026-01-01T00:00:00Z");
            assert!(tool.completion(&event).is_some());
            event["toolCalls"] = json!([{}]);
            event["tool_calls"] = json!([{}]);
            event["payload"] = json!({"type":"task_started"});
            event["message"] = json!({"stop_reason":"tool_use"});
            assert!(tool.completion(&event).is_none());
        }
    }

    #[test]
    fn detects_all_four_log_layouts_and_ignores_partial_tool_steps() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        for (tool, relative, mut event) in [
            (
                Tool::Codex,
                "2026/01/01/rollout-1.jsonl",
                json!({"type":"event_msg","payload":{"type":"task_complete"}}),
            ),
            (
                Tool::Claude,
                "project/id.jsonl",
                json!({"type":"assistant","message":{"stop_reason":"end_turn"}}),
            ),
            (
                Tool::Gemini,
                "proj/chats/session-1.jsonl",
                json!({"type":"gemini","content":[{"text":"done"}]}),
            ),
            (
                Tool::Antigravity,
                "id/.system_generated/logs/transcript.jsonl",
                json!({"type":"PLANNER_RESPONSE","source":"MODEL","content":"done","status":"DONE"}),
            ),
        ] {
            assert!(tool.accepts(Path::new(relative)));
            let path = dir.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            event[if tool == Tool::Antigravity {
                "created_at"
            } else {
                "timestamp"
            }] = json!("2026-01-01T00:00:00Z");
            std::fs::write(&path, format!("{{}}\n{event}\n")).unwrap();
            assert!(latest(&path, tool).is_some());
            std::fs::write(&path, format!("{event}\n{{\"type\":\"user\"}}\n")).unwrap();
            assert_eq!(latest(&path, tool), None);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gemini_skips_only_timestamp_patches_and_stops_at_unfinished_turns() {
        let path = std::env::temp_dir().join(format!("{}.jsonl", uuid::Uuid::new_v4()));
        let time = "2026-01-01T00:00:00Z";
        let done = json!({"type":"gemini","timestamp":time,"content":"done"});
        let patch = json!({"$set":{"lastUpdated":time}});
        std::fs::write(&path, format!("{done}\n{patch}\n")).unwrap();
        assert_eq!(latest(&path, Tool::Gemini), Tool::Gemini.completion(&done));
        for row in [
            json!({"type":"user"}),
            json!({"$set":{"lastUpdated":time,"messages":[]}}),
            json!({"type":"user","$set":{"lastUpdated":time}}),
            json!({"type":"gemini","timestamp":time,"content":"wait","toolCalls":[{}]}),
            json!({"type":"gemini","timestamp":time,"content":[{"text":"wait"},{"functionCall":{}}]}),
            json!({"type":"gemini","timestamp":time,"content":[{"text":"  "}]}),
        ] {
            std::fs::write(&path, format!("{done}\n{row}\n{patch}\n")).unwrap();
            assert_eq!(latest(&path, Tool::Gemini), None, "{row}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn claude_api_error_is_not_a_completion() {
        let error = json!({"type":"assistant","message":{"stop_reason":"end_turn"},
            "timestamp":"2026-01-01T00:00:00Z","isApiErrorMessage":true});
        assert_eq!(Tool::Claude.completion(&error), None);
    }

    #[test]
    fn four_client_writes_reach_the_watcher_once_each() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let clients = [
            (
                Tool::Codex,
                "sessions",
                "2026/01/01/rollout-test.jsonl",
                json!({"type":"event_msg","payload":{"type":"task_complete"}}),
            ),
            (
                Tool::Claude,
                "projects",
                "project/id.jsonl",
                json!({"type":"assistant","message":{"stop_reason":"end_turn"}}),
            ),
            (
                Tool::Gemini,
                "tmp",
                "project/chats/session-test.jsonl",
                json!({"type":"gemini","content":"done"}),
            ),
            (
                Tool::Antigravity,
                "brain",
                "id/.system_generated/logs/transcript.jsonl",
                json!({"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","content":"done"}),
            ),
        ];
        let roots = clients
            .iter()
            .map(|(tool, root, path, _)| {
                let root = dir.join(root);
                std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
                (root, *tool)
            })
            .collect();
        let mut watch = SessionWatch::with_roots(roots).unwrap();
        watch.refresh();
        assert_eq!(watch.watched.len(), clients.len());
        let now = chrono::Utc::now().to_rfc3339();
        for (tool, root, path, mut event) in clients.clone() {
            event[if tool == Tool::Antigravity {
                "created_at"
            } else {
                "timestamp"
            }] = json!(now);
            let tail = match tool {
                Tool::Gemini => json!({"$set":{"lastUpdated":now}}).to_string(),
                Tool::Claude => json!({"type":"last-prompt"}).to_string(),
                _ => String::new(),
            };
            std::fs::write(dir.join(root).join(path), format!("{event}\n{tail}\n")).unwrap();
        }
        let mut results = vec![];
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            results.extend(watch.collect());
            if results.len() >= clients.len() {
                break;
            }
        }
        assert_eq!(results.len(), clients.len(), "{results:?}");
        for (tool, ..) in clients {
            assert!(results.contains(&tool), "missing {tool:?}");
        }
        drop(watch);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_writes_only_and_no_duplicate_notifications() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let root = dir.join(".gemini/tmp/proj/chats");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("session-test.json");
        let mut watch =
            SessionWatch::with_roots(vec![(dir.join(".gemini/tmp"), Tool::Gemini)]).unwrap();
        watch.refresh();
        let old = json!({"messages":[{"type":"gemini","timestamp":"2020-01-01T00:00:00Z","content":"old"}]});
        std::fs::write(&path, old.to_string()).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(watch.collect().is_empty());
        let new = json!({"messages":[{"type":"gemini","timestamp":chrono::Utc::now().to_rfc3339(),"content":"test"}]});
        std::fs::write(&path, new.to_string()).unwrap();
        let mut output = vec![];
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(100));
            output.extend(watch.collect());
            if !output.is_empty() {
                break;
            }
        }
        assert_eq!(output, vec![Tool::Gemini]);
        watch
            .pending
            .insert(path, Instant::now() - Duration::from_secs(1));
        assert!(watch.collect().is_empty());
        drop(watch);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
