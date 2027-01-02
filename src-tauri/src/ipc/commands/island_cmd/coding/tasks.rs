//! State changes are driven by callbacks. Only the idle deadline uses a clock.
use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
const HOUR: i64 = 3600000;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    #[serde(flatten)]
    info: insights::Info,
    issue: Option<api::Issue>,
    id: String,
    source: &'static str,
    state: &'static str,
    restored: bool,
    #[serde(skip)]
    checkpoint: i64,
    updated: i64,
    elapsed: Option<i64>,
    quota: [u8; 0],
    quota_at: i64,
    #[serde(skip)]
    route: Option<(String, String)>,
    #[serde(skip)]
    turn: String,
    #[serde(skip)]
    previous: VecDeque<String>,
    #[serde(skip)]
    last: Option<Action>,
    idle: bool,
    // Only fixed phase names and timestamps are sent to the island. Never keep
    // commands, request bodies, or the client's turn identifier in the trace.
    timeline: VecDeque<(&'static str, i64)>,
    #[serde(skip)]
    faults: VecDeque<i64>,
    frequent_failures: bool,
    #[serde(skip)]
    retries: u16,
    #[serde(skip)]
    requests: VecDeque<u64>,
}
#[derive(Default, Debug, Clone, Serialize)]
pub(super) struct Monitor {
    ready: bool,
    last: [i64; 5],
    date: i32,
    failures: u32,
    limits: u32,
    retries: u32,
}
static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());
static STATUS: Mutex<Option<Monitor>> = Mutex::new(None);
#[derive(Default)]
pub(super) struct Tracker {
    items: HashMap<(Tool, String), Task>,
    stats: Monitor,
    cache: Option<recovery::Cache>,
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
impl Monitor {
    fn reset_day(&mut self, at: i64) {
        let today = insights::date(at);
        if self.date != today {
            self.date = today;
            self.failures = 0;
            self.limits = 0;
            self.retries = 0;
        }
    }
}
impl Task {
    fn route(e: &Event) -> Option<(String, String)> {
        if e.tool == Tool::Codex {
            uuid::Uuid::parse_str(&e.session)
                .ok()
                .map(|id| ("codex".into(), id.to_string()))
        } else {
            None
        }
    }
    fn new(e: &Event) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            source: e.tool.name(),
            state: "unknown",
            restored: false,
            checkpoint: 0,
            updated: 0,
            elapsed: None,
            quota: [],
            quota_at: 0,
            info: Default::default(),
            issue: None,
            turn: String::new(),
            previous: VecDeque::new(),
            idle: false,
            timeline: VecDeque::new(),
            faults: VecDeque::new(),
            frequent_failures: false,
            last: None,
            retries: 0,
            requests: VecDeque::new(),
            route: Self::route(e),
        }
    }
    fn active(&self) -> bool {
        matches!(self.state, "running" | "waiting")
    }
    fn idle_due(&self, time: i64) -> bool {
        !self.restored
            && !self.idle
            && self.state == "running"
            && (180_000..900_000).contains(&(time - self.updated))
            && !matches!(
                self.info.detail,
                Some("运行命令" | "正在构建" | "开发服务" | "执行测试" | "后台运行中")
            )
            && !self.issue.is_some_and(|i| i.retrying)
    }
    fn record_phase(&mut self) {
        if !self.active() {
            return;
        }
        let phase = if self.state == "waiting" {
            "等待确认"
        } else if self.issue.is_some_and(|i| i.retrying) {
            "正在重试"
        } else {
            self.info.detail.unwrap_or("运行中")
        };
        if self.timeline.back().is_some_and(|(name, _)| *name == phase) {
            return;
        }
        if self.timeline.len() == 24 {
            self.timeline.pop_front();
        }
        self.timeline.push_back((phase, self.updated));
    }

    fn apply(&mut self, e: &Event, stats: &mut Monitor) -> bool {
        use Action::*;
        let kind = e.action;
        let changed = !e.turn.is_empty() && !self.turn.is_empty() && e.turn != self.turn;
        if e.at < self.updated || (changed && self.previous.contains(&e.turn)) {
            return false;
        }
        let first = self.last.is_none();
        let start = matches!(kind, Begin | Compact)
            || kind == Model && (e.tool == super::Tool::Antigravity || changed);
        if !first && !self.active() && !start && !changed {
            return false;
        }
        if !first && !e.turn.is_empty() && e.turn == self.turn && !self.active() {
            return false;
        }
        if changed && !start && !matches!(kind, Model | Tool | Wait) {
            return false;
        }
        if kind == End && !self.active() {
            return false;
        }
        if !self.restored
            && !changed
            && kind == Begin
            && self.last == Some(Begin)
            && e.at - self.updated < 1000
        {
            return false;
        }
        if matches!(kind, Response | RequestError | RequestCancelled) {
            // An attempt ID, when provided, survives intervening tool events.
            // Different requests may legitimately have identical token counts.
            if let Some(id) = e.call {
                if self.requests.contains(&id) {
                    return false;
                }
                if self.requests.len() == 64 {
                    self.requests.pop_front();
                }
                self.requests.push_back(id);
            } else if !changed && kind == Response && self.last == Some(kind) {
                return false;
            }
        }
        if kind == RequestError
            && e.call.is_none()
            && self.last == Some(kind)
            && self.issue == e.issue
        {
            return false;
        }
        let new = first
            || changed
            || (kind == Begin && (e.turn.is_empty() || self.turn.is_empty()))
            || !self.active();
        if new {
            self.timeline.clear();
            if changed {
                self.previous.push_back(self.turn.clone());
                if self.previous.len() > 16 {
                    self.previous.pop_front();
                }
            }
            self.turn = e.turn.clone();
            self.elapsed = Some(0);
            self.issue = None;
            self.retries = 0;
        } else {
            if self.turn.is_empty() {
                self.turn = e.turn.clone();
            }
            if self.state == "running" {
                self.elapsed = self.elapsed.map(|n| n.saturating_add(e.at - self.updated));
            }
        }
        if self.restored {
            self.route = Self::route(e);
            self.restored = false;
            self.info.detail = None;
        }
        self.info.observe(e, new);
        self.updated = e.at;
        self.idle = false;
        let pending = !new && self.issue.is_some();
        let cancelled = !new && self.last == Some(RequestCancelled);
        let prior = self.last.replace(kind);
        self.state = match kind {
            Wait => "waiting",
            Cancel => "stopped",
            Failed => "failed",
            End | Stop if cancelled => "stopped",
            End | Stop if pending => "failed",
            End => "unknown",
            Stop => "done",
            _ => "running",
        };
        if matches!(kind, Failed | RequestError) {
            if let Some(issue) = e.issue {
                if (prior == Some(Model) || !pending)
                    && (issue.status == Some(429) || issue.category == api::Category::Limit)
                {
                    stats.limits += 1;
                }
                if kind == RequestError || !pending || issue.status.is_some() {
                    self.issue = Some(issue);
                }
                if issue.retrying {
                    stats.retries += 1;
                }
            }
        } else if kind == Model && pending && prior == Some(RequestError) {
            self.retries = self.retries.saturating_add(1);
            if let Some(issue) = &mut self.issue {
                if !issue.retrying {
                    stats.retries += 1;
                }
                issue.retrying = true;
                issue.attempt = Some(self.retries);
            }
        } else if matches!(kind, Response | Cancel | RequestCancelled) {
            self.issue = None;
            self.retries = 0;
        }
        // Count an unsuccessful request once, even when Stop/Failed follows.
        // A new turn may fail again in the same session within the window.
        self.faults.retain(|at| e.at - *at < 300_000);
        if kind == RequestError || (kind == Failed && !pending) {
            if self.faults.len() == 3 {
                self.faults.pop_front();
            }
            self.faults.push_back(e.at);
        }
        self.frequent_failures = self.faults.len() >= 3
            && (self.state == "failed" || self.issue.is_some() || kind == RequestError);
        self.record_phase();
        if self.state == "failed" {
            stats.failures += 1;
        }
        self.state == "done"
    }
}
impl Tracker {
    pub(super) fn configure(&mut self, cfg: &crate::config::OverlayConfig) {
        let mask = recovery::mask(cfg);
        if let Some(cache) = &mut self.cache {
            if let Err(error) = cache.configure(mask) {
                tracing::warn!(?error, "cannot change activity cache selection");
                self.cache = None;
            }
        } else {
            self.cache = recovery::Cache::open(mask)
                .map_err(|error| tracing::warn!(?error, "activity cache unavailable"))
                .ok();
        }
    }
    pub(super) fn restore(&mut self) {
        let Some(cache) = &self.cache else {
            return;
        };
        let Ok(events) = cache.checkpoints(now()) else {
            return;
        };
        for event in events {
            let key = (event.tool, event.session.clone());
            if self.items.get(&key).is_some_and(|t| t.updated >= event.at) {
                continue;
            }
            if event.action == Action::End {
                if self.items.get(&key).is_some_and(Task::active) {
                    self.items.remove(&key);
                }
                continue;
            }
            let mut task = Task::new(&event);
            task.apply(&event, &mut self.stats);
            task.restored = true;
            task.timeline.clear();
            task.info.detail = Some("等待更新");
            task.elapsed = None;
            task.checkpoint = event.at;
            self.items.insert(key, task);
        }
    }
    pub(super) fn ingest(&mut self, e: Event) -> Option<Notice> {
        let time = now();
        if e.session.is_empty() || e.session.len() > 160 || e.at.abs_diff(time) > 60_000 {
            return None;
        }
        self.stats.reset_day(time);
        let last = &mut self.stats.last[e.tool as usize];
        *last = (*last).max(e.at);
        // A child cannot finish or reopen the root. Dedicated subagent events belong to the parent.
        if e.child || e.action == Action::Session {
            return None;
        }
        let key = (e.tool, recovery::key(&e.session));
        if !self.items.contains_key(&key) {
            // A trailing interrupt or subagent notification isn't a new conversation.
            if e.action == Action::End
                || (e.tool == Tool::Codex
                    && matches!(e.action, Action::Cancel | Action::Agent | Action::AgentEnd))
            {
                return None;
            }
            if !codex_index::accept(&e) {
                return None;
            }
        }
        let task = self.items.entry(key).or_insert_with(|| Task::new(&e));
        let previous = task.state;
        let done = task.apply(&e, &mut self.stats);
        if task.updated == e.at
            && task.last == Some(e.action)
            && (task.state != previous || e.at - task.checkpoint >= 15_000)
        {
            if let Some(cache) = &mut self.cache {
                if let Err(error) = cache.save(&e) {
                    tracing::warn!(?error, "cannot save activity checkpoint");
                } else {
                    task.checkpoint = e.at;
                }
            }
        }
        if done {
            let mut notice = Notice::coding(task.source);
            notice.session = Some(task.id.clone());
            // Task::apply already rejected duplicate, stale and failed turns.
            if e.tool == Tool::Codex && e.action == Action::Stop {
                notice.reply = e.reply.map(|reply| reply.0);
            }
            Some(notice)
        } else {
            None
        }
    }
    pub(super) fn maintain(&mut self, app: &AppHandle, alert: bool) {
        let time = now();
        let mut idle_changed = false;
        for task in self.items.values_mut() {
            if alert && task.idle_due(time) {
                task.idle = true;
                idle_changed = true;
                let mut notice = Notice::coding(task.source);
                notice.session = Some(task.id.clone());
                notice.title = "3 分钟未收到新活动".into();
                notice.body = "任务可能仍在运行，可返回客户端查看".into();
                let _ = notice.send(app);
            }
        }
        let len = self.items.len();
        self.items.retain(|_, t| time - t.updated < 24 * HOUR);
        if idle_changed
            || len != self.items.len()
            || self.stats.ready != READY.load(Ordering::Acquire)
            || self.stats.date != insights::date(time)
        {
            self.stats.reset_day(time);
            self.publish(app);
        }
    }
    pub(super) fn publish(&mut self, app: &AppHandle) {
        let time = now();
        let mut snapshot: Vec<_> = self.items.values().cloned().collect();
        snapshot.sort_by_key(|t| {
            (
                !(t.active() && time - t.updated < 900_000),
                std::cmp::Reverse(t.updated),
            )
        });
        if snapshot.len() > 32 {
            snapshot.truncate(32);
            self.items
                .retain(|_, t| snapshot.iter().any(|s| s.id == t.id));
        }
        self.stats.ready = READY.load(Ordering::Acquire);
        *TASKS.lock().unwrap() = snapshot;
        *STATUS.lock().unwrap() = Some(self.stats.clone());
        replay(app);
    }
}
pub(super) fn replay(app: &AppHandle) {
    let snapshot = TASKS.lock().unwrap().clone();
    let monitor = STATUS.lock().unwrap().clone().unwrap_or_default();
    let _ = app.emit("island:monitor", monitor);
    crate::ipc::commands::window_cmd::screens::broadcast(app, "island:tasks", &snapshot);
    let _ = app.emit_to(active_overlay_label(), "island:tasks", snapshot);
}
pub(super) fn clear(app: &AppHandle) {
    TASKS.lock().unwrap().clear();
    *STATUS.lock().unwrap() = None;
    replay(app);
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

pub(in crate::ipc::commands::island_cmd) fn open(
    app: &AppHandle,
    source: &str,
    id: &str,
    only_tool: bool,
) -> Result<String, AppError> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop {
        return Err(AppError::Invalid("灵动岛未开启".into()));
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
        }
    }
    let exe = match source {
        "Codex" => "codex.exe",
        "Claude Code" => "claude.exe",
        "Gemini CLI" => "gemini.exe",
        "Antigravity" => "antigravity.exe",
        "VS Code Copilot" => "code.exe",
        _ => return Err(AppError::Invalid("未知工具".into())),
    };
    super::super::tray_apps::activate(app, exe, false)?;
    Ok("tool".into())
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
