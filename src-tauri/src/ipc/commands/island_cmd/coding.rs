//! Only monitor changed files. Codex notifications may include a bounded final-answer excerpt.
mod insights;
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

    // Read event tags only. Task state and the visible phase must agree.
    fn thought_detail(self, v: &Value) -> Option<&'static str> {
        let p = &v["payload"];
        match self {
            Self::Codex => {
                let kind = match p["type"].as_str()? {
                    "item_started" | "item_completed" => p["item"]["type"].as_str()?,
                    other => other,
                };
                match kind {
                    "Reasoning"
                    | "reasoning"
                    | "agent_reasoning"
                    | "agent_reasoning_raw_content" => Some("推理中"),
                    "Thinking" | "thinking" => Some("思考中"),
                    _ => None,
                }
            }
            Self::Claude => v["message"]["content"]
                .as_array()?
                .iter()
                .any(|p| matches!(p["type"].as_str(), Some("thinking" | "redacted_thinking")))
                .then_some("思考中"),
            Self::Gemini => (!v["thoughts"].as_array()?.is_empty()).then_some("思考中"),
            Self::Antigravity => None,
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
    read_batch(path, &mut 0)
}

// Retain only byte offsets. JSON snapshots can be rewritten in place.
fn read_batch(path: &Path, cursor: &mut u64) -> Option<Vec<Value>> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let json = path.extension()?.to_str()? == "json";
    let limit = if json { 4 * 1024 * 1024 } else { 256 * 1024 };
    if json && len > limit {
        return None;
    }
    let offset = if !json && *cursor <= len { *cursor } else { 0 };
    let start = offset.max(len.saturating_sub(limit));
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    f.take(len - start).read_to_end(&mut bytes).ok()?;
    if json {
        let mut v: Value = serde_json::from_slice(&bytes).ok()?;
        let rows = v["messages"].as_array_mut()?;
        return Some(rows.split_off(rows.len().saturating_sub(256)));
    }
    *cursor = bytes
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(start, |i| start + i as u64 + 1);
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

// Read only the final answer. Never use prompts, tool output, progress updates
// or a previous turn as fallback when the completion payload omits the text.
fn codex_reply(rows: &[Value], index: usize) -> Option<&str> {
    let end = &rows[index]["payload"];
    if let Some(text) = end["last_agent_message"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    {
        return Some(text);
    }
    for row in rows[..index].iter().rev() {
        let payload = &row["payload"];
        if let (Some(a), Some(b)) = (end["turn_id"].as_str(), payload["turn_id"].as_str()) {
            if a != b {
                break;
            }
        }
        match (row["type"].as_str(), payload["type"].as_str()) {
            (Some("event_msg"), Some("agent_message")) if payload["phase"] == "final_answer" => {
                return payload["message"].as_str();
            }
            (Some("response_item"), Some("message"))
                if payload["role"] == "assistant" && payload["phase"] == "final_answer" =>
            {
                return payload["content"]
                    .as_array()?
                    .iter()
                    .filter(|part| part["type"] == "output_text")
                    .filter_map(|part| part["text"].as_str())
                    .find(|text| !text.trim().is_empty());
            }
            (Some("event_msg"), Some("token_count")) => continue,
            _ => break,
        }
    }
    None
}

fn excerpt(text: &str) -> Option<String> {
    let mut chars = text.trim().chars();
    let mut out: String = chars.by_ref().take(240).collect();
    if out.is_empty() {
        return None;
    }
    // Suppress the entire excerpt before IPC, including partial credentials
    // at the truncation boundary. Only final assistant messages reach here.
    let lower = out.to_ascii_lowercase();
    if [
        "```",
        "-----begin ",
        "bearer ",
        "authorization:",
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "api_key",
        "api-key",
        "apikey",
        "password",
        "secret",
        "access_token",
        "token=",
        "token:",
        "--token",
        "--header",
        "密钥",
        "密码",
        "私钥",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || out
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|word| word.len() >= 32)
    {
        return Some("回复可能包含敏感信息，请在客户端查看".to_owned());
    }
    if chars.next().is_some() {
        out.push('…');
    }
    Some(out)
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
    watcher: RecommendedWatcher,
    events: mpsc::Receiver<PathBuf>,
    watched: HashSet<PathBuf>,
    pending: HashMap<PathBuf, Instant>,
    offsets: HashMap<PathBuf, u64>,
    last: HashMap<(PathBuf, String), i64>,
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
            watcher,
            events,
            watched: HashSet::new(),
            pending: HashMap::new(),
            offsets: HashMap::new(),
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

    fn collect(&mut self) -> Vec<Notice> {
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
            if self.offsets.len() >= 128 && !self.offsets.contains_key(path) {
                self.offsets.clear();
            }
            let cursor = self.offsets.entry(path.clone()).or_default();
            let incremental = *cursor > 0;
            let Some(mut rows) = read_batch(path, cursor) else {
                return false;
            };
            if rows.is_empty() {
                return false;
            }
            // Recover a final answer written in a previous batch only when
            // the explicit completion omits its own text.
            if incremental
                && *tool == Tool::Codex
                && rows
                    .iter()
                    .enumerate()
                    .any(|(i, v)| tool.completion(v).is_some() && codex_reply(&rows, i).is_none())
            {
                if let Some(tail) = records(path) {
                    rows = tail;
                }
            }
            let link = self.tasks.ingest(root, path, *tool, &rows, now, self.since);
            let mut add = |time: i64, index: Option<usize>| {
                if time < self.since || !(now - 90_000..=now + 5000).contains(&time) {
                    return;
                }
                let turn = index
                    .and_then(|i| rows[i]["payload"]["turn_id"].as_str())
                    .unwrap_or_default();
                let key = (path.clone(), turn.to_owned());
                if self
                    .last
                    .get(&key)
                    .is_some_and(|last| !turn.is_empty() || *last >= time)
                {
                    return;
                }
                self.last.insert(key, time);
                let mut notice = Notice::coding(tool.name());
                notice.session = link.clone();
                if let Some(body) = index.and_then(|i| codex_reply(&rows, i)).and_then(excerpt) {
                    notice.body = body;
                }
                notices.push((time, notice));
            };
            if *tool == Tool::Codex {
                // A single filesystem event can cover several turns, including
                // a completion followed immediately by the next task_started.
                for (i, row) in rows.iter().enumerate() {
                    if let Some(time) = tool.completion(row) {
                        add(time, Some(i));
                    }
                }
            } else if let Some(time) = completion(&rows, *tool) {
                add(time, None);
            }
            false
        });
        notices.sort_by_key(|(time, _)| *time);
        notices.into_iter().map(|(_, notice)| notice).collect()
    }
}

// Hooks carry only a source name. Coalesce fallback signals, never actual session results.
#[derive(Default)]
struct HookFallbacks {
    pending: HashMap<&'static str, Instant>,
    last: HashMap<String, Instant>,
}

impl HookFallbacks {
    fn signal(&mut self, name: &'static str, now: Instant) {
        if !self
            .last
            .get(name)
            .is_some_and(|at| now.duration_since(*at) < Duration::from_secs(4))
        {
            self.pending.entry(name).or_insert(now);
        }
    }
    fn completed(&mut self, name: &str, now: Instant) {
        self.pending.remove(name);
        self.last.insert(name.into(), now);
    }
    fn flush(&mut self, now: Instant, mut notify: impl FnMut(&str)) {
        self.pending.retain(|&name, start| {
            if now.duration_since(*start) < Duration::from_millis(1800) {
                return true;
            }
            self.last.insert(name.into(), now);
            notify(name);
            false
        });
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
        let mut hooks = HookFallbacks::default();
        while !crate::app::is_shutting_down() {
            let cfg = app.state::<AppState>().config.snapshot().overlay;
            if cfg.desktop && cfg.coding_notifications {
                if cfg.coding_hooks {
                    if signals.is_empty() {
                        signals = super::hooks::Signal::listen();
                    }
                } else {
                    signals.clear();
                    hooks.pending.clear();
                }
                for name in signals.iter().filter_map(|s| s.take()) {
                    hooks.signal(name, Instant::now());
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
                    for notice in finished {
                        hooks.completed(&notice.source, Instant::now());
                        let _ = notice.send(&app);
                    }
                }
                hooks.flush(Instant::now(), |name| {
                    let _ = Notice::coding(name).send(&app);
                });
                tick = (tick + 1) % 20;
            } else {
                hooks = HookFallbacks::default();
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
    fn hook_bursts_only_fall_back_once_per_source() {
        let mut hooks = HookFallbacks::default();
        let start_instant = Instant::now();
        let at = |ms| start_instant + Duration::from_millis(ms);
        hooks.signal("Codex", at(0));
        hooks.signal("Codex", at(800));
        hooks.signal("Claude Code", at(1000));
        hooks.completed("Claude Code", at(1100));
        hooks.flush(at(1799), |_| panic!("too early"));
        let mut sent = vec![];
        hooks.flush(at(1800), |name| sent.push(name.to_owned()));
        assert_eq!(sent, ["Codex"]);
        hooks.signal("Codex", at(2000));
        hooks.flush(at(4500), |_| panic!("duplicate"));
        hooks.signal("Codex", at(6000));
        assert_eq!(hooks.pending.len(), 1);
    }
    #[test]
    fn codex_uses_only_the_current_final_answer_and_limits_unicode() {
        let end = json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":"a"}});
        let answer = json!({"type":"event_msg","payload":{"type":"agent_message",
            "phase":"final_answer","message":"最终回复","turn_id":"a"}});
        let token = json!({"type":"event_msg","payload":{"type":"token_count"}});
        assert_eq!(
            codex_reply(&[answer.clone(), token, end.clone()], 2),
            Some("最终回复")
        );
        let response = json!({"type":"response_item","payload":{"type":"message","role":"assistant",
            "phase":"final_answer","content":[{"type":"output_text","text":"回复正文"}]}});
        assert_eq!(codex_reply(&[response, end.clone()], 1), Some("回复正文"));
        for boundary in [
            json!({"type":"event_msg","payload":{"type":"task_started"}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"用户输入"}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","phase":"commentary","message":"进度"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","output":"工具输出"}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","phase":"final_answer","turn_id":"b","message":"别的会话"}}),
            end.clone(),
        ] {
            assert!(codex_reply(&[answer.clone(), boundary, end.clone()], 2).is_none());
        }
        assert_eq!(excerpt("   "), None);
        for answer in [
            "curl -H 'Authorization: Bearer private'",
            "API_KEY=example",
            "```sh\ncmd",
        ] {
            assert_eq!(
                excerpt(answer).as_deref(),
                Some("回复可能包含敏感信息，请在客户端查看")
            );
        }
        assert_eq!(
            excerpt(&"音乐🎧".repeat(90)).unwrap(),
            "音乐🎧".repeat(80) + "…"
        );
    }

    #[test]
    fn codex_collects_batched_turns_once_even_when_a_new_turn_started() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rollout-sample.jsonl");
        let mut watch = SessionWatch::with_roots(vec![(dir.clone(), Tool::Codex)]).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        let row = |id: &str, body: &str| {
            json!({"type":"event_msg","timestamp":now,
            "payload":{"type":"task_complete","turn_id":id,"last_agent_message":body}})
        };
        let next = json!({"type":"event_msg","timestamp":now,"payload":{"type":"task_started","turn_id":"c"}});
        let rows = [
            row("a", "第一轮"),
            row("a", "第一轮"),
            row("b", "第二轮"),
            next,
        ];
        std::fs::write(
            &path,
            rows.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let changed = Instant::now() - Duration::from_secs(1);
        watch.pending.insert(path.clone(), changed);
        let batch = watch.collect();
        assert_eq!(
            batch.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(),
            ["第一轮", "第二轮"]
        );
        assert!(batch[0].session.is_some() && batch[0].session == batch[1].session);
        watch.pending.insert(path.clone(), changed);
        assert!(watch.collect().is_empty());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn partial_lines_and_truncation() {
        use std::io::Write;
        let file = std::env::temp_dir().join(format!("{}.jsonl", uuid::Uuid::new_v4()));
        std::fs::write(&file, b"{\"id\":1}\n{\"id\":").unwrap();
        let mut pos = 0;
        assert_eq!(read_batch(&file, &mut pos).unwrap(), vec![json!({"id":1})]);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(b"2}\n")
            .unwrap();
        assert_eq!(read_batch(&file, &mut pos).unwrap(), vec![json!({"id":2})]);
        assert!(read_batch(&file, &mut pos).unwrap().is_empty());
        std::fs::write(&file, b"{}\n").unwrap();
        assert_eq!(read_batch(&file, &mut pos).unwrap(), vec![json!({})]);
        std::fs::remove_file(file).unwrap();
    }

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
            results.extend(watch.collect().into_iter().map(|n| n.source));
            if results.len() >= clients.len() {
                break;
            }
        }
        assert_eq!(results.len(), clients.len(), "{results:?}");
        for (tool, ..) in clients {
            assert!(
                results.iter().any(|name| name == tool.name()),
                "missing {tool:?}"
            );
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
        assert_eq!(output.len(), 1);
        assert_eq!(output[0].source, Tool::Gemini.name());
        watch
            .pending
            .insert(path, Instant::now() - Duration::from_secs(1));
        assert!(watch.collect().is_empty());
        drop(watch);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
