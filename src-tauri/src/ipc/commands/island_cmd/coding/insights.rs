use super::*;
use chrono::{Local, TimeZone};
use serde::Serialize;
use std::collections::BTreeSet;
type Usage = [u64; 3];
fn usage(v: &Value) -> Option<Usage> {
    let input = v["input_tokens"].as_u64()?;
    let cached = v["cached_input_tokens"].as_u64()?;
    Some([
        input.checked_sub(cached)?,
        v["output_tokens"].as_u64()?,
        cached,
    ])
}
fn add(a: &mut Option<Usage>, b: Usage) {
    let a = a.get_or_insert([0; 3]);
    for (n, x) in a.iter_mut().zip(b) {
        *n = n.saturating_add(x);
    }
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Build {
    name: &'static str,
    start: i64,
    end: Option<i64>,
    success: Option<bool>,
    server: bool,
    #[serde(skip)]
    id: String,
    #[serde(skip)]
    process: Option<u64>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub(super) struct Info {
    pub detail: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    session: Option<Usage>,
    round: Option<Usage>,
    day: Option<Usage>,
    date: i32,
    context: Option<[u64; 2]>,
    changes: Option<[usize; 3]>,
    build: Option<Build>,
    #[serde(skip)]
    pub cwd: Option<PathBuf>,
    #[serde(skip)]
    seen: i64,
    #[serde(skip)]
    keys: BTreeSet<u64>,
    #[serde(skip)]
    files: BTreeSet<u64>,
    #[serde(skip)]
    calls: BTreeSet<u64>,
    #[serde(skip)]
    started: bool,
    #[serde(skip)]
    messages: BTreeSet<u64>,
}
fn hash(v: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
fn date(at: i64) -> i32 {
    use chrono::Datelike;
    Local
        .timestamp_millis_opt(at)
        .single()
        .map_or(0, |d| d.num_days_from_ce())
}

/// Codex's current `custom_tool_call` format embeds the exec request in a
/// JavaScript expression rather than JSON `arguments`. Extract only the
/// command field so classification never needs to expose the remaining input.
fn embedded_command(input: &str) -> Option<String> {
    for key in [
        "cmd",
        "command",
        "\"cmd\"",
        "\"command\"",
        "'cmd'",
        "'command'",
    ] {
        let mut from = 0;
        while let Some(found) = input[from..].find(key) {
            let pos = from + found;
            let start = pos + key.len();
            if !input[..pos].trim_end().ends_with(['{', ',']) {
                from = start;
                continue;
            }
            let Some(rest) = input.get(start..).map(str::trim_start) else {
                break;
            };
            let Some(rest) = rest.strip_prefix(':').map(str::trim_start) else {
                from = start;
                continue;
            };
            let quote = rest.as_bytes().first().copied()?;
            if !matches!(quote, b'\'' | b'"' | 96) {
                from = start;
                continue;
            }
            let mut out = String::new();
            let mut escaped = false;
            for ch in rest[1..].chars() {
                if escaped {
                    out.push(match ch {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        other => other,
                    });
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == quote as char {
                    return (!out.trim().is_empty()).then_some(out);
                } else {
                    out.push(ch);
                }
            }
            return None;
        }
    }
    None
}

fn classify(cmd: &str) -> (&'static str, Option<(&'static str, bool)>) {
    let lower = cmd.trim().trim_start_matches("& ").to_ascii_lowercase();
    let mut args = lower.split_ascii_whitespace();
    let exe = args
        .next()
        .unwrap_or("")
        .trim_matches(['\'', '"', '&'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd");
    let action = args
        .find(|s| !matches!(*s, "run" | "exec" | "--" | "--silent"))
        .unwrap_or("");
    let name = match exe {
        "cargo" => "Cargo",
        "npm" => "npm",
        "pnpm" => "pnpm",
        "vite" => "Vite",
        "tsc" => "TypeScript",
        "vitest" => "Vitest",
        "npx" if matches!(action, "vite" | "tsc" | "vitest") => {
            return classify(lower.trim_start_matches("npx").trim_start())
        }
        "get-content" | "cat" | "rg" | "ls" | "type" | "get-childitem" | "head" | "tail"
        | "select-string" => return ("读取文件", None),
        "set-content" | "add-content" | "apply_patch" => return ("修改代码", None),
        _ => return ("运行命令", None),
    };
    let server = matches!(action, "dev" | "serve" | "start" | "watch" | "preview")
        || (exe == "vite" && action != "build")
        || lower
            .split_ascii_whitespace()
            .any(|x| x == "--watch" || x == "-w");
    let test = matches!(action, "test" | "nextest" | "e2e") || exe == "vitest";
    if !test
        && !server
        && !matches!(
            action,
            "build" | "check" | "clippy" | "lint" | "typecheck" | "fmt"
        )
        && exe != "tsc"
    {
        return ("运行命令", None);
    }
    (
        if server {
            "开发服务"
        } else if test {
            "执行测试"
        } else {
            "正在构建"
        },
        Some((name, server)),
    )
}
fn message_usage(tool: Tool, v: &Value) -> Option<(&str, Usage)> {
    let (id, tokens) = match tool {
        Tool::Claude if v["type"] == "assistant" && v["isApiErrorMessage"] != true => {
            let message = &v["message"];
            let u = &message["usage"];
            let input = u["input_tokens"]
                .as_u64()?
                .checked_add(u["cache_creation_input_tokens"].as_u64()?)?;
            (
                message["id"].as_str()?,
                [
                    input,
                    u["output_tokens"].as_u64()?,
                    u["cache_read_input_tokens"].as_u64()?,
                ],
            )
        }
        Tool::Gemini if v["type"] == "gemini" => {
            let u = &v["tokens"];
            let cached = u["cached"].as_u64()?;
            let output = u["output"].as_u64()?.checked_add(u["thoughts"].as_u64()?)?;
            let input = u["input"].as_u64()?;
            if input.checked_add(output)? != u["total"].as_u64()? {
                return None;
            }
            (
                v["id"].as_str()?,
                [input.checked_sub(cached)?, output, cached],
            )
        }
        _ => return None,
    };
    (!id.is_empty()).then_some((id, tokens))
}
impl Info {
    fn record(&mut self, delta: Usage, at: i64) {
        if self.date != date(at) {
            self.date = date(at);
            self.day = None;
        }
        add(&mut self.day, delta);
        if self.started {
            add(&mut self.round, delta);
        }
    }

    pub(super) fn observe(&mut self, tool: Tool, v: &Value, at: i64, state: Option<&str>) {
        if (at < self.seen && at != 0) || (tool == Tool::Claude && v["isSidechain"] == true) {
            return;
        }
        let p = &v["payload"];
        if let Some(path) = p["cwd"]
            .as_str()
            .or_else(|| v["cwd"].as_str())
            .filter(|s| s.as_bytes().get(1) == Some(&b':') && Path::new(s).is_absolute())
        {
            // A tool may run in a temporary subdirectory. Prefer session metadata
            // for display and never send the absolute working directory.
            if self.cwd.is_none()
                || matches!(v["type"].as_str(), Some("session_meta" | "turn_context"))
            {
                self.project = Path::new(path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.chars().filter(|c| !c.is_control()).take(96).collect());
                self.cwd = Some(path.into());
            }
        }
        if at == 0 {
            return;
        }
        if at > self.seen {
            self.seen = at;
            self.keys.clear();
        }
        if self.keys.len() >= 256 || !self.keys.insert(hash(v)) {
            return;
        }
        if state == Some("start") {
            self.round = None;
            self.changes = None;
            self.files.clear();
            self.calls.clear();
            self.started = true;
            self.detail = Some("分析中");
            self.build = None;
        }
        let kind = p["type"].as_str().unwrap_or_default();
        // These clients expose per-message counters. Distinct IDs avoid
        // counting a streamed response or a repeated tail twice.
        if let Some((id, delta)) = message_usage(tool, v) {
            if self.messages.len() < 8192 && self.messages.insert(hash(id)) {
                add(&mut self.session, delta);
                self.record(delta, at);
            }
        }
        if tool == Tool::Codex && kind == "token_count" {
            let info = &p["info"];
            let last = &info["last_token_usage"];
            if let Some(cap) = info["model_context_window"].as_u64().filter(|n| *n > 0) {
                self.context = last["total_tokens"].as_u64().map(|n| [n, cap]);
            } else if !info.is_null() {
                self.context = None;
            }
            if let Some(total) = usage(&info["total_token_usage"]) {
                let delta = match self.session {
                    Some(old) if (0..3).all(|i| total[i] >= old[i]) => {
                        Some(std::array::from_fn(|i| total[i] - old[i]))
                    }
                    _ => usage(last),
                };
                self.session = Some(total);
                if let Some(delta) = delta.filter(|d| *d != [0; 3]) {
                    self.record(delta, at);
                }
            }
        }
        if tool == Tool::Codex && kind == "patch_apply_end" && p["success"] == true && self.started
        {
            if let (Some(changes), Some(id)) = (p["changes"].as_object(), p["call_id"].as_str()) {
                if self.calls.len() < 2048 && self.calls.insert(hash(id)) {
                    for (file, change) in changes {
                        let (plus, minus) = match change["type"].as_str() {
                            Some(kind @ ("add" | "delete")) => {
                                let Some(content) = change["content"].as_str() else {
                                    continue;
                                };
                                let count = content.lines().count();
                                if kind == "add" {
                                    (count, 0)
                                } else {
                                    (0, count)
                                }
                            }
                            Some("update") => {
                                let Some(diff) = change["unified_diff"].as_str() else {
                                    continue;
                                };
                                diff.lines().fold((0, 0), |(a, d), s| {
                                    (
                                        a + usize::from(
                                            s.starts_with('+') && !s.starts_with("+++ "),
                                        ),
                                        d + usize::from(
                                            s.starts_with('-') && !s.starts_with("--- "),
                                        ),
                                    )
                                })
                            }
                            _ => continue,
                        };
                        if self.files.len() >= 8192 {
                            break;
                        }
                        self.files.insert(hash(file));
                        let counts = self.changes.get_or_insert([0; 3]);
                        counts[0] = self.files.len();
                        counts[1] += plus;
                        counts[2] += minus;
                    }
                }
            }
        }
        let claude = v["message"]["content"].as_array().and_then(|a| {
            a.iter()
                .find(|c| c["type"] == "tool_use" || c["type"] == "tool_result")
        });
        let call = claude
            .or_else(|| v["toolCalls"].as_array()?.last())
            .or_else(|| v["tool_calls"].as_array()?.last())
            .unwrap_or(p);
        let name = call["name"]
            .as_str()
            .or_else(|| call["function"]["name"].as_str())
            .unwrap_or("");
        let id = call["call_id"]
            .as_str()
            .or_else(|| call["tool_use_id"].as_str())
            .or_else(|| call["id"].as_str())
            .unwrap_or("");
        if name == "write_stdin" {
            let process = call["arguments"]
                .as_str()
                .and_then(|a| serde_json::from_str::<Value>(a).ok())
                .and_then(|args| args["session_id"].as_u64());
            if let Some(b) = self.build.as_mut().filter(|b| {
                b.end.is_none() && process.is_some() && process == b.process && !id.is_empty()
            }) {
                b.id = id.to_owned();
            }
            return;
        }
        if matches!(
            kind,
            "exec_command_end" | "function_call_output" | "custom_tool_call_output"
        ) || call["type"] == "tool_result"
        {
            if let Some(b) = self
                .build
                .as_mut()
                .filter(|b| !id.is_empty() && b.id == id && b.end.is_none())
            {
                if let Some(process) = p["output"].as_str().and_then(|s| {
                    s.lines().take(5).find_map(|line| {
                        line.strip_prefix("Process running with session ID ")?
                            .trim()
                            .parse::<u64>()
                            .ok()
                    })
                }) {
                    b.process = Some(process);
                    return;
                }
                b.end = Some(at);
                b.success = p["exit_code"]
                    .as_i64()
                    .map(|x| x == 0)
                    .or_else(|| call["is_error"].as_bool().map(|x| !x))
                    .or_else(|| {
                        let text = p["output"]
                            .as_str()?
                            .lines()
                            .take(4)
                            .find_map(|s| s.strip_prefix("Process exited with code "))?;
                        Some(text.trim().parse::<i32>().ok()? == 0)
                    });
            }
            // A quick call and its output often arrive in one filesystem batch.
            // Keep the last action until the next explicit reasoning/tool event.
            if tool != Tool::Codex
                || !matches!(self.detail, Some("读取文件" | "修改代码" | "运行命令"))
            {
                self.detail = Some("分析中");
            }
        } else if tool == Tool::Codex
            && kind == "item_completed"
            && p["item"]["type"] == "CommandExecution"
        {
            let cmd = &p["item"]["command"];
            if let Some(command) = cmd.as_str().or_else(|| cmd.as_array()?.last()?.as_str()) {
                self.detail = Some(classify(command).0);
            }
        } else if kind == "patch_apply_begin"
            || (tool == Tool::Codex
                && name == "exec"
                && call["input"]
                    .as_str()
                    .is_some_and(|s| s.contains("tools.apply_patch(")))
            || matches!(
                name,
                "apply_patch"
                    | "Write"
                    | "Edit"
                    | "MultiEdit"
                    | "write_file"
                    | "replace"
                    | "write_to_file"
                    | "replace_file_content"
            )
        {
            self.detail = Some("修改代码");
        } else if matches!(
            name,
            "Read"
                | "Grep"
                | "Glob"
                | "read_file"
                | "read_many_files"
                | "view_file"
                | "list_directory"
        ) {
            self.detail = Some("读取文件");
        } else if kind == "exec_command_begin"
            || matches!(
                name,
                "exec_command"
                    | "exec"
                    | "Bash"
                    | "shell_command"
                    | "run_shell_command"
                    | "run_command"
            )
        {
            let args = call["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_default();
            let embedded = call["input"].as_str().and_then(embedded_command);
            let cmd = call["input"]["command"]
                .as_str()
                .or_else(|| call["args"]["command"].as_str())
                .or_else(|| args["cmd"].as_str())
                .or_else(|| args["command"].as_str())
                .or_else(|| p["command"].as_array()?.last()?.as_str())
                .or(embedded.as_deref())
                .unwrap_or("");
            let (detail, build) = classify(cmd);
            self.detail = Some(detail);
            if let Some((name, server)) = build {
                self.build = Some(Build {
                    name,
                    server,
                    id: id.to_owned(),
                    process: None,
                    start: at,
                    end: None,
                    success: None,
                });
            }
        } else if let Some(detail) = tool.thought_detail(v) {
            self.detail = Some(detail);
        } else if kind == "agent_message" {
            self.detail = Some("分析中");
        }
        if matches!(state, Some("done" | "stopped" | "failed")) {
            self.detail = None;
            if let Some(b) = self.build.as_mut().filter(|b| b.end.is_none()) {
                b.end = Some(at);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn dedupe_and_midnight() {
        let mut stats = Info::default();
        let row = |n| json!({"payload":{"type":"token_count","info":{"model_context_window":128000,"last_token_usage":{"input_tokens":9,"cached_input_tokens":4,"output_tokens":1,"total_tokens":10},"total_token_usage":{"input_tokens":n,"cached_input_tokens":4,"output_tokens":1}}}});
        stats.observe(Tool::Codex, &row(30), 1, None);
        stats.observe(Tool::Codex, &json!({}), 2, Some("start"));
        for at in [3, 4] {
            stats.observe(Tool::Codex, &row(37), at, None);
        }
        assert_eq!(stats.round, Some([7, 0, 0]));
        stats.observe(Tool::Codex, &row(40), 86400003, None);
        assert_eq!(stats.day, Some([3, 0, 0]));
        assert_eq!(stats.context, Some([10, 128000]));
    }
    #[test]
    fn builds_require_a_matching_exit_and_hide_arguments() {
        let mut info = Info::default();
        let begin = json!({"payload":{"type":"function_call","name":"exec_command","call_id":"call1","arguments":r#"{"cmd":"pnpm run build --private"}"#}});
        info.observe(Tool::Codex, &begin, 100, None);
        for (id, at) in [("other", 120), ("call1", 135)] {
            info.observe(
                Tool::Codex,
                &json!({"payload":{"type":"exec_command_end","call_id":id,"exit_code":1}}),
                at,
                None,
            );
        }
        assert!(!serde_json::to_string(&info).unwrap().contains("private"));
        let b = info.build.unwrap();
        assert_eq!((b.name, b.end, b.success), ("pnpm", Some(135), Some(false)));
    }
    #[test]
    fn yielded_build_waits_for_its_process_result() {
        let mut info = Info::default();
        for (i,payload) in [
            json!({"type":"function_call","name":"exec_command","call_id":"a","arguments":r#"{"cmd":"npm run dev"}"#}),
            json!({"type":"function_call_output","call_id":"a","output":"Process running with session ID 123\n"}),
            json!({"type":"function_call","name":"write_stdin","call_id":"b","arguments":r#"{"session_id":123}"#}),
        ].into_iter().enumerate() {
            info.observe(Tool::Codex,&json!({"payload":payload}),100+i as i64,None);
        }
        assert_eq!(info.build.as_ref().unwrap().end, None);
        info.observe(Tool::Codex,&json!({"payload":{"type":"function_call_output","call_id":"b","output":"Process exited with code 0\n"}}),200,None);
        let b = info.build.unwrap();
        assert_eq!(
            (b.start, b.end, b.success, b.server),
            (100, Some(200), Some(true), true)
        );
    }
    #[test]
    fn per_message_deduplication() {
        let mut claude = Info::default();
        claude.observe(Tool::Claude, &json!({}), 1, Some("start"));
        let msg = json!({"type":"assistant","message":{"id":"m1","usage":{"input_tokens":10,"output_tokens":3,"cache_creation_input_tokens":2,"cache_read_input_tokens":4}}});
        for t in 2..5 {
            claude.observe(Tool::Claude, &msg, t, None);
        }
        assert_eq!(claude.round, Some([12, 3, 4]));
        let gemini = json!({"type":"gemini","id":"g1","tokens":{"input":13,"cached":3,"output":4,"thoughts":2,"total":19}});
        assert_eq!(
            message_usage(Tool::Gemini, &gemini),
            Some(("g1", [10, 6, 3]))
        );
    }
    #[test]
    fn only_confirmed_patches() {
        let mut stats = Info::default();
        stats.observe(Tool::Codex, &json!({}), 2, Some("start"));
        for at in 3..6 {
            stats.observe(Tool::Codex,&json!({"payload":{"type":"patch_apply_end","call_id":"a","success":true,"changes":{"secret.rs":{"type":"update","unified_diff":"-abc\n+def\n+ghi"}}}}),at,None);
        }
        assert_eq!(stats.changes, Some([1, 2, 1]));
        assert!(!serde_json::to_string(&stats).unwrap().contains("secret"));
        assert_eq!(classify("npm run dev").1, Some(("npm", true)));
        assert_eq!(classify("cargo test --lib").0, "执行测试");
    }

    #[test]
    fn codex_custom_exec_reports_the_real_tool_phase() {
        assert_eq!(
            embedded_command(r#"const r=await tools.exec_command({cmd:"Get-Content src/App.tsx",workdir:"C:\\repo"});"#)
                .as_deref(),
            Some("Get-Content src/App.tsx")
        );
        let mut info = Info::default();
        info.observe(
            Tool::Codex,
            &json!({
                "type": "response_item",
                "payload": {
                    "type": "custom_tool_call",
                    "name": "exec",
                    "call_id": "read-1",
                    "input": r#"const r=await tools.exec_command({cmd:"Get-Content src/App.tsx"});"#
                }
            }),
            100,
            None,
        );
        assert_eq!(info.detail, Some("读取文件"));

        info.observe(
            Tool::Codex,
            &json!({
                "type": "response_item",
                "payload": {
                    "type": "custom_tool_call",
                    "name": "exec",
                    "call_id": "test-1",
                    "input": r#"const r=await tools.exec_command({cmd:"cargo test --lib"});"#
                }
            }),
            101,
            None,
        );
        assert_eq!(info.detail, Some("执行测试"));
    }

    #[test]
    fn codex_batched_calls_are_visible_until_reasoning_resumes() {
        let mut info = Info::default();
        for (i, (input, action)) in [
            (
                r#"await tools.exec_command({"cmd":"Get-Content private.txt"})"#,
                "读取文件",
            ),
            ("await tools.apply_patch(patch)", "修改代码"),
            ("await tools.exec_command({cmd:'git status'})", "运行命令"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = 10 + i as i64 * 2;
            info.observe(
                Tool::Codex,
                &json!({"payload":{"type":"custom_tool_call","name":"exec","input":input}}),
                at,
                None,
            );
            info.observe(
                Tool::Codex,
                &json!({"payload":{"type":"custom_tool_call_output"}}),
                at + 1,
                None,
            );
            assert_eq!(info.detail, Some(action));
            assert!(!serde_json::to_string(&info).unwrap().contains("private"));
        }
        info.observe(
            Tool::Codex,
            &json!({"payload":{"type":"reasoning"}}),
            20,
            None,
        );
        assert_eq!(info.detail, Some("推理中"));
    }

    #[test]
    fn project_and_thought_status_exclude_paths_and_message_bodies() {
        let mut info = Info::default();
        info.observe(
            Tool::Codex,
            &json!({"type":"session_meta","payload":{"cwd":r"C:\private\Sysora"}}),
            0,
            None,
        );
        info.observe(
            Tool::Codex,
            &json!({"payload":{"type":"agent_reasoning","cwd":r"C:\private\Sysora\src","text":"private"}}),
            1, Some("running"),
        );
        assert_eq!(info.detail, Some("推理中"));
        info.observe(
            Tool::Claude,
            &json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"private"}]}}),
            2, Some("running"),
        );
        assert_eq!(info.detail, Some("思考中"));
        let data = serde_json::to_value(&info).unwrap();
        assert_eq!(data["project"], "Sysora");
        assert_eq!(info.cwd.as_deref(), Some(Path::new(r"C:\private\Sysora")));
        assert!(!data.to_string().contains("private"));
        info.observe(Tool::Claude, &json!({}), 3, Some("done"));
        assert!(info.detail.is_none());
    }

    #[test]
    fn codex_custom_patch_call_reports_editing() {
        let mut info = Info::default();
        info.observe(
            Tool::Codex,
            &json!({
                "type": "response_item",
                "payload": {
                    "type": "custom_tool_call",
                    "name": "apply_patch",
                    "call_id": "patch-1",
                    "input": "*** Begin Patch"
                }
            }),
            100,
            None,
        );
        assert_eq!(info.detail, Some("修改代码"));
    }
}
