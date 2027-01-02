use super::*;
use chrono::{Local, TimeZone};
type Usage = [u64; 3];
fn add(a: &mut Option<Usage>, b: Usage) {
    let a = a.get_or_insert([0; 3]);
    for (n, x) in a.iter_mut().zip(b) {
        *n = n.saturating_add(x);
    }
}
pub(super) fn date(at: i64) -> i32 {
    use chrono::Datelike;
    Local
        .timestamp_millis_opt(at)
        .single()
        .map_or(0, |d| d.num_days_from_ce())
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) enum Command {
    Read,
    Edit,
    Run,
    Build(String, bool, bool),
}
pub(super) fn classify_tool(v: &Value) -> Command {
    let name = v["tool_name"]
        .as_str()
        .or_else(|| v["toolCall"]["name"].as_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match name.as_str() {
        "read"
        | "grep"
        | "glob"
        | "read_file"
        | "view_file"
        | "list_dir"
        | "search_file_content"
        | "list_directory"
        | "grep_search" => Command::Read,
        "edit_file"
        | "edit"
        | "write"
        | "multiedit"
        | "replace"
        | "apply_patch"
        | "write_file"
        | "write_to_file"
        | "replace_file_content"
        | "multi_replace_file_content" => Command::Edit,
        _ => {
            let cmd = v["tool_input"]["command"]
                .as_str()
                .or_else(|| v["toolCall"]["args"]["CommandLine"].as_str())
                .unwrap_or("");
            match classify(cmd) {
                (label, Some((tool, server))) => {
                    Command::Build(tool.to_owned(), server, label == "执行测试")
                }
                ("读取文件", _) => Command::Read,
                ("修改代码", _) => Command::Edit,
                _ => Command::Run,
            }
        }
    }
}
#[derive(Debug, Clone, Serialize)]
struct Build {
    name: String,
    start: i64,
    end: Option<i64>,
    success: Option<bool>,
    server: bool,
    #[serde(skip)]
    call: Option<u64>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct Info {
    pub detail: Option<&'static str>,
    project: Option<String>,
    #[serde(rename = "projectKey")]
    project_key: Option<String>,
    session: Option<Usage>,
    round: Option<Usage>,
    #[serde(rename = "roundRequests")]
    round_requests: u32,
    day: Option<Usage>,
    date: i32,
    build: Option<Build>,
    #[serde(skip)]
    pub cwd: Option<PathBuf>,
}
impl Info {
    pub fn observe(&mut self, e: &Event, new: bool) {
        if new {
            self.round = None;
            self.round_requests = 0;
            self.detail = None;
            self.build = None;
        }
        if let Some(path) = &e.cwd {
            if path.is_absolute()
                && path
                    .to_str()
                    .is_some_and(|p| p.as_bytes().get(1) == Some(&b':'))
            {
                // Equal folder names on different drives should have distinct
                // colours without sending their paths to the overlay.
                self.project_key = Some(
                    super::recovery::key(&path.to_string_lossy().to_lowercase())[..12].to_owned(),
                );
                self.project = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.chars().take(64).collect());
                self.cwd = Some(path.clone());
            }
        }
        if let Some(usage) = e.usage {
            if self.date != date(e.at) {
                self.date = date(e.at);
                self.day = None;
            }
            add(&mut self.day, usage);
            add(&mut self.round, usage);
            self.round_requests = self.round_requests.saturating_add(1);
            add(&mut self.session, usage);
        }
        use Action::*;
        if e.action == ToolEnd {
            if let Some(build) = self.build.as_mut().filter(|b| {
                b.end.is_none()
                    && (b.call.is_some() && b.call == e.call
                        || b.call.is_none() && matches!(e.command, Some(Command::Build(..))))
            }) {
                build.end = Some(e.at);
                build.success = e.success;
            }
        }
        if matches!(e.action, Stop | End | Cancel | Failed) {
            if let Some(build) = self.build.as_mut().filter(|b| b.end.is_none()) {
                build.end = Some(e.at);
            }
        }
        self.detail = match e.action {
            RequestCancelled => Some("请求已取消"),
            Compact => Some("压缩中"),
            Model | Response | RequestError
                if self.detail == Some("压缩中") && e.tool != super::Tool::Gemini =>
            {
                self.detail
            }
            Model => Some("请求模型"),
            RequestError => Some("请求异常"),
            Agent => Some("子任务运行中"),
            Background => Some("后台运行中"),
            Begin | Compacted | ToolEnd | Response | AgentEnd => Some("分析中"),
            Tool => Some(match &e.command {
                Some(Command::Read) => "读取文件",
                Some(Command::Edit) => "修改代码",
                Some(Command::Build(name, server, test)) => {
                    self.build = Some(Build {
                        name: name.clone(),
                        start: e.at,
                        end: None,
                        success: None,
                        server: *server,
                        call: e.call,
                    });
                    if *server {
                        "开发服务"
                    } else if *test {
                        "执行测试"
                    } else {
                        "正在构建"
                    }
                }
                _ => "运行命令",
            }),
            _ => None,
        };
    }
}
