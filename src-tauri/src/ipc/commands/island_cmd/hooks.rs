//! Reversible per-client hook configuration. Restore old journals before migration.
use super::TakeoverStatus;
use crate::ai::backend::utils::fs::atomic_write;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

mod pipe;
mod review;
pub(super) use pipe::receive;
pub(super) use review::{codex_review, confirm};
pub fn handle_signal() -> bool {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    if flag.as_deref() == Some(std::ffi::OsStr::new("--island-uninstall"))
        && args.len() == 0
        && std::env::current_exe().is_ok_and(|p| callback_path(&p) == p)
    {
        super::takeover::uninstall_hooks();
        return true;
    }
    let legacy = flag.as_deref() == Some(std::ffi::OsStr::new(FLAG));
    if !legacy && flag.as_deref() != Some(std::ffi::OsStr::new(EVENT_FLAG)) {
        return false;
    }
    let index = args.next().and_then(|a| a.to_str()?.parse::<usize>().ok());
    if legacy && index == Some(0) && args.next().is_none() {
        return true;
    }
    use std::io::{self, IsTerminal, Read, Write};
    let mut input = io::stdin().lock();
    if !input.is_terminal() {
        let mut bytes = Vec::new();
        let _ = input
            .by_ref()
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes);
        let _ = io::copy(&mut input, &mut io::sink());
        if !legacy && bytes.len() <= 4 * 1024 * 1024 {
            if let Some(event) = index.and_then(|i| super::coding::parse(i, &bytes)) {
                pipe::send(&event);
            }
        }
    }
    let _ = writeln!(io::stdout().lock(), "{{}}");
    true
}

const SOURCES: [(&str, &str); 5] = [
    ("Codex", "notify"),
    ("Claude Code", "Stop"),
    ("Gemini CLI", "AfterAgent"),
    ("Antigravity", "Stop"),
    ("VS Code Copilot", "Stop"),
];
const FLAG: &str = "--island-complete";
const EVENT_FLAG: &str = "--island-event";
pub(super) const EVENTS: [&[&str]; 5] = [
    &[
        "SessionStart",
        "SessionEnd",
        "UserPromptSubmit",
        "PreModelRequest",
        "PostModelRequest",
        "PreToolUse",
        "PostToolUse",
        "PermissionRequest",
        "PreCompact",
        "PostCompact",
        "SubagentStart",
        "SubagentStop",
        "Stop",
        "Interrupt",
    ],
    &[
        "SessionStart",
        "SessionEnd",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PermissionRequest",
        "PermissionDenied",
        "PreCompact",
        "PostCompact",
        "SubagentStart",
        "SubagentStop",
        "Stop",
        "StopFailure",
        "Interrupt",
    ],
    &[
        "SessionStart",
        "SessionEnd",
        "BeforeAgent",
        "BeforeModel",
        "BeforeTool",
        "AfterTool",
        "Notification",
        "PreCompress",
        "AfterAgent",
    ],
    &[
        "SessionStart",
        "PreInvocation",
        "PostInvocation",
        "PreToolUse",
        "PostToolUse",
        "Stop",
    ],
    &[
        "SessionStart",
        "SessionEnd",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PreCompact",
        "Stop",
    ],
];

pub(super) fn selected(cfg: &crate::config::OverlayConfig, index: usize) -> bool {
    let key = [
        "hookCodex",
        "hookClaude",
        "hookGemini",
        "hookAgy",
        "hookCopilot",
    ][index];
    cfg.island_options.get(key).map_or(index != 4, |v| v == "1")
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(super) struct Installed {
    #[serde(default)]
    applied: bool,
    #[serde(default)]
    events: bool,
    #[serde(default)]
    existing: Vec<String>,
    #[serde(default)]
    preserved: Vec<String>,
    #[serde(default)]
    codex_stop: bool,
    exe: String,
    absent: bool,
    new_hooks: bool,
    new_event: bool,
    home: PathBuf,
}

impl Installed {
    pub(super) fn belongs_to(&self, exe: &Path) -> bool {
        Path::new(&self.exe) == exe
    }
}

pub(super) struct Edit {
    name: &'static str,
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
    remove: bool,
}

fn transform(
    index: usize,
    source: &str,
    record: &Installed,
    remove: bool,
) -> Result<Option<String>, ()> {
    if record.events {
        return event_config(index, source, record, remove);
    }
    let event = if record.codex_stop {
        "Stop"
    } else {
        SOURCES[index].1
    };
    let index_string = index.to_string();
    if index == 0 && !record.codex_stop {
        let mut doc = source.parse::<toml_edit::DocumentMut>().map_err(|_| ())?;
        let args = [record.exe.as_str(), FLAG, index_string.as_str()];
        if let Some(existing) = doc.get("notify") {
            let ours = existing.as_array().is_some_and(|a| {
                a.iter()
                    .map(|s| s.as_str())
                    .eq(args.iter().copied().map(Some))
            });
            if !ours {
                return if remove { Ok(None) } else { Err(()) };
            }
            if !remove {
                return Ok(None);
            }
            doc.remove("notify");
        } else if remove {
            return Ok(None);
        } else {
            let mut command = toml_edit::Array::new();
            for arg in args {
                command.push(arg);
            }
            doc.insert("notify", toml_edit::value(command));
        }
        return Ok(Some(doc.to_string()));
    }
    let mut doc: Value = serde_json::from_str(source).map_err(|_| ())?;
    let root = doc.as_object_mut().ok_or(())?;
    if !remove
        && (root.get("disableAllHooks") == Some(&Value::Bool(true))
            || root.get("tools").and_then(|v| v.get("enableHooks")) == Some(&Value::Bool(false)))
    {
        return Err(());
    }
    let exe = record.exe.replace('\\', "/");
    if exe.contains(['"', '%', '$', '!', '\n', '\r', char::from(96)]) {
        return Err(());
    }
    let command = format!("\"{exe}\" {FLAG} {index}");
    let command = if record.codex_stop {
        format!("{command} --stop")
    } else {
        command
    };
    let group = json!({"hooks":[{"type":"command","command":command}]});
    if remove && !root.contains_key("hooks") {
        return Ok(None);
    }
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(())?;
    if remove && !hooks.contains_key(event) {
        return Ok(None);
    }
    let groups = hooks
        .entry(event)
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or(())?;
    if let Some(pos) = groups.iter().position(|g| *g == group) {
        if !remove {
            return Ok(None);
        }
        groups.remove(pos);
        if groups.is_empty() && record.new_event {
            hooks.remove(event);
        }
        if hooks.is_empty() && record.new_hooks {
            root.remove("hooks");
        }
    } else if remove {
        return Ok(None);
    } else {
        groups.push(group);
    }
    Ok(Some(
        serde_json::to_string_pretty(&doc).map_err(|_| ())? + "\n",
    ))
}

// A quoted executable at the start of a PowerShell command is a string
// expression. Use a literal path where possible. For Program Files, use the
// absolute Windows command processor with AutoRun disabled in either shell.
fn codex_command(exe: &str) -> Result<String, ()> {
    let safe = |c: char| c.is_alphanumeric() || r":\/._-~".contains(c);
    let bare = |s: &str| s.chars().all(safe);
    let path = exe.replace('/', "\\");
    let invocation = if bare(&path) {
        path
    } else {
        if !path.chars().all(|c| safe(c) || " ()".contains(c)) {
            return Err(());
        }
        let cmd =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or(())?).join(r"System32\cmd.exe");
        let cmd = cmd
            .to_str()
            .filter(|s| bare(s) && cmd.is_absolute())
            .ok_or(())?;
        format!(r#"{cmd} /d /c call "{path}""#)
    };
    Ok(format!("{invocation} {EVENT_FLAG} 0"))
}

fn codex_group(command: &str) -> Value {
    json!({"hooks":[{"type":"command","command":command,"timeout":2}]})
}

fn event_config(
    index: usize,
    source: &str,
    record: &Installed,
    remove: bool,
) -> Result<Option<String>, ()> {
    let mut doc: Value = serde_json::from_str(source).map_err(|_| ())?;
    if !remove && (doc["disableAllHooks"] == true || doc["tools"]["enableHooks"] == false) {
        return Err(());
    }
    let exe = record.exe.replace('\\', "/");
    if exe.contains(['"', '%', '$', '!', '\n', '\r', '\x60']) {
        return Err(());
    }
    let previous =
        (index == 0 && record.applied).then(|| codex_group(&format!(r#""{exe}" {EVENT_FLAG} 0"#)));
    let command = if index == 0 {
        codex_command(&record.exe)?
    } else {
        format!("\"{exe}\" {EVENT_FLAG} {index}")
    };
    let timeout = if index == 2 { 2000 } else { 2 };
    let handler = if index == 4 {
        json!({"type":"command","exec":record.exe,"args":[EVENT_FLAG,"4"],"timeoutSec":2})
    } else if index == 1 {
        // Claude's direct exec form works with both PowerShell and Git Bash.
        json!({"type":"command","command":record.exe,"args":[EVENT_FLAG,index.to_string()],"timeout":timeout})
    } else {
        json!({"type":"command","command":command,"timeout":timeout})
    };
    if !remove && index == 3 && doc["sysora-island"]["enabled"] == false {
        return Err(());
    }
    let key = if index == 3 { "sysora-island" } else { "hooks" };
    let obj = doc.as_object_mut().ok_or(())?;
    if index == 4 && record.absent && !remove {
        obj.entry("version").or_insert(json!(1));
    }
    if remove && !obj.contains_key(key) {
        return Ok(None);
    }
    let hooks = obj
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(())?;
    let mut changed = false;
    for &name in EVENTS[index] {
        // AGY groups only tool events by matcher. The other four take handlers directly.
        let group = match index {
            3 if matches!(name, "PreToolUse" | "PostToolUse") => {
                json!({"matcher":".*","hooks":[&handler]})
            }
            3 | 4 => handler.clone(),
            _ => json!({"hooks":[&handler]}),
        };
        if remove && (!hooks.contains_key(name) || record.preserved.iter().any(|n| n == name)) {
            continue;
        }
        let groups = hooks
            .entry(name)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or(())?;
        // Migrate only our exact previous command in its original slot. Codex
        // retains disabled states and requires review of the new command.
        if let Some(old) = &previous {
            if let Some(pos) = groups.iter().position(|g| g == old) {
                if record.preserved.iter().any(|s| s == name) || groups.contains(&group) {
                    return Err(());
                }
                groups[pos] = group.clone();
                changed = true;
            }
        }
        if let Some(pos) = groups.iter().position(|g| *g == group) {
            if remove {
                groups.remove(pos);
                if groups.is_empty() && !record.existing.iter().any(|n| n == name) {
                    hooks.remove(name);
                }
                changed = true;
            }
        } else if !remove {
            // Do not reinstall a callback removed by the user.
            if record.applied {
                return Err(());
            }
            groups.push(group.clone());
            changed = true;
        }
    }
    if remove && hooks.is_empty() && record.new_hooks {
        obj.remove(key);
    }
    if !changed {
        return Ok(None);
    }
    if remove
        && index == 4
        && record.absent
        && obj.len() == 1
        && obj.get("version") == Some(&json!(1))
    {
        obj.remove("version");
    }
    Ok(Some(
        serde_json::to_string_pretty(&doc).map_err(|_| ())? + "\n",
    ))
}

fn contents(path: &Path) -> Result<Option<String>, ()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 2 * 1024 * 1024 => {
            std::fs::read_to_string(path).map(Some).map_err(|_| ())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(()),
    }
}

fn prepare_one(
    index: usize,
    base: &Path,
    exe: &Path,
    enable: bool,
    saved: &mut BTreeMap<String, Installed>,
    status: &mut TakeoverStatus,
) -> Result<Option<Edit>, ()> {
    let name = SOURCES[index].0;
    if !enable && !saved.contains_key(name) {
        return Ok(None);
    }
    if !base.is_absolute() || !exe.is_absolute() {
        return Err(());
    }
    let prior = saved.get(name);
    if !base.is_dir() && prior.is_none() && index != 4 {
        return Ok(None);
    }
    let modern = prior.map_or(true, |r| r.events);
    let codex_stop = prior.is_some_and(|r| r.codex_stop);
    let path = base.join(match index {
        0 if modern || codex_stop => "hooks.json",
        0 => "config.toml",
        3 => "config/hooks.json",
        4 => "hooks/sysora-island.json",
        _ => "settings.json",
    });
    if index == 3
        && prior.is_none()
        && !["antigravity", "antigravity-cli", "antigravity-ide"]
            .iter()
            .any(|d| base.join(d).is_dir())
    {
        return Ok(None);
    }
    if index == 2
        && prior.is_none()
        && !base.join("settings.json").exists()
        && !base.join("tmp").is_dir()
    {
        return Ok(None);
    }
    let key = if index == 3 { "sysora-island" } else { "hooks" };
    let before = contents(&path)?;
    let source = before
        .as_deref()
        .unwrap_or(if index == 0 && !codex_stop && !modern {
            ""
        } else {
            "{}"
        });
    let json = serde_json::from_str::<Value>(source).unwrap_or(Value::Null);
    let mut record = prior.cloned().unwrap_or(Installed {
        preserved: vec![],
        applied: false,
        events: true,
        existing: json[key]
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default(),
        codex_stop,
        exe: exe.to_str().ok_or(())?.into(),
        home: base.to_owned(),
        absent: before.is_none(),
        new_hooks: json.get(key).is_none(),
        new_event: false,
    });
    if base != record.home {
        return Err(());
    }
    let remove = !enable || !modern || Path::new(&record.exe) != exe;
    let change = transform(index, source, &record, remove)?;
    if change.is_none() {
        if remove {
            saved.remove(name);
        } else {
            if let Some(old) = saved.get_mut(name) {
                old.applied = true;
            }
            status.hooks.push(name.into());
        }
        return Ok(None);
    }
    let mut after = change;
    if remove
        && record.absent
        && after
            .as_ref()
            .is_some_and(|s| matches!(s.trim(), "" | "{}"))
    {
        after = None;
    }
    if !remove {
        if prior.is_none() {
            let installed: Value =
                serde_json::from_str(after.as_deref().ok_or(())?).map_err(|_| ())?;
            record.preserved = EVENTS[index]
                .iter()
                .filter(|&&event| json[key][event] == installed[key][event])
                .map(|&event| event.to_owned())
                .collect();
        }
        saved.insert(name.into(), record);
    }
    Ok(Some(Edit {
        name,
        path,
        before,
        after,
        remove,
    }))
}

fn callback_path(exe: &Path) -> PathBuf {
    // Never alternate between the GUI and the helper during rebuilds.
    exe.with_file_name("SysoraEvent.exe")
}

// Dry run the same checks as install. Never return existing hooks or file contents.
pub(super) fn preview() -> Vec<(String, String, Vec<String>)> {
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    let Ok(exe) = std::env::current_exe() else {
        return vec![];
    };
    let exe = callback_path(&exe);
    super::coding::client_dirs(&home)
        .into_iter()
        .enumerate()
        .map(|(i, base)| {
            let mut status = TakeoverStatus::default();
            let label = if !exe.is_file() {
                "缺少 SysoraEvent.exe".into()
            } else {
                match prepare_one(i, &base, &exe, true, &mut BTreeMap::new(), &mut status) {
                    Ok(Some(edit)) => format!(
                        "{} {}",
                        if edit.before.is_some() {
                            "追加到"
                        } else {
                            "新建"
                        },
                        edit.path.display()
                    ),
                    Ok(None) if !status.hooks.is_empty() => "已存在".into(),
                    Ok(None) => "未检测到客户端配置，跳过".into(),
                    Err(_) => "配置不可用或已禁用，跳过".into(),
                }
            };
            (
                SOURCES[i].0.to_owned(),
                label,
                EVENTS[i].iter().map(|n| n.to_string()).collect(),
            )
        })
        .collect()
}

pub(super) fn prepare(
    home: &Path,
    exe: &Path,
    enabled: [bool; 5],
    saved: &mut BTreeMap<String, Installed>,
    status: &mut TakeoverStatus,
) -> Vec<Edit> {
    if !enabled.contains(&true) && saved.is_empty() {
        return vec![];
    }
    let helper = callback_path(exe);
    let exe = helper.as_path();
    let missing = !exe.is_file();
    if enabled.contains(&true) && missing {
        status
            .warnings
            .push("找不到 SysoraEvent.exe，编程回调已暂停".into());
    }
    let dirs = super::coding::client_dirs(home);
    let mut edits = vec![];
    for (i, base) in dirs.iter().enumerate() {
        if enabled[i] && missing {
            continue;
        }
        match prepare_one(i, base, exe, enabled[i], saved, status) {
            Ok(Some(edit)) => edits.push(edit),
            Ok(None) => {}
            Err(_) => status
                .warnings
                .push(format!("{} 回调未更改，请检查已有配置", SOURCES[i].0)),
        }
    }
    edits
}

pub(super) fn apply(
    edits: Vec<Edit>,
    saved: &mut BTreeMap<String, Installed>,
    status: &mut TakeoverStatus,
) {
    for edit in edits {
        let unchanged = contents(&edit.path).is_ok_and(|actual| actual == edit.before);
        let ok = unchanged
            && match edit.after {
                Some(s) => {
                    edit.path
                        .parent()
                        .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                        && atomic_write(&edit.path, &s, "编程事件回调").is_ok()
                }
                None => std::fs::remove_file(&edit.path).is_ok(),
            };
        if ok {
            if edit.remove {
                saved.remove(edit.name);
            } else {
                if let Some(old) = saved.get_mut(edit.name) {
                    old.applied = true;
                }
                status.hooks.push(edit.name.into());
            }
        } else {
            status
                .warnings
                .push(format!("{} 配置变化或无法写入", edit.name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record() -> Installed {
        Installed {
            applied: true,
            events: false,
            existing: vec![],
            preserved: vec![],
            codex_stop: false,
            exe: r"C:\Program Files\Sysora\sysora.exe".into(),
            home: PathBuf::new(),
            absent: false,
            new_hooks: true,
            new_event: true,
        }
    }
    #[test]
    fn keeps_codex_notify_and_other_toml() {
        let r = record();
        assert!(transform(0, "notify = ['other']", &r, false).is_err());
        let before = "# config\n[model]\nx = 1\n";
        let installed = transform(0, before, &r, false).unwrap().unwrap();
        assert!(transform(0, &installed, &r, false).unwrap().is_none());
        let restored = transform(0, &installed, &r, true).unwrap().unwrap();
        assert!(restored.contains(before));
        assert!(!restored.contains(FLAG));
    }
    #[test]
    fn removes_only_our_group_and_preserves_later_edits() {
        for index in [1, 2] {
            let r = record();
            let original = json!({"hooks":{(SOURCES[index].1):[{"hooks":[{"type":"command","command":"other"}]}]}});
            let changed = transform(index, &original.to_string(), &r, false)
                .unwrap()
                .unwrap();
            assert!(transform(index, &changed, &r, false).unwrap().is_none());
            let mut v: Value = serde_json::from_str(&changed).unwrap();
            v["other"] = json!(true);
            let result = transform(index, &v.to_string(), &r, true).unwrap().unwrap();
            let mut restored: Value = serde_json::from_str(&result).unwrap();
            assert_eq!(
                restored.as_object_mut().unwrap().remove("other"),
                Some(json!(true))
            );
            assert_eq!(restored, original);
        }
    }

    #[test]
    fn codex_existing_notify_uses_stop_without_touching_original_command() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&base).unwrap();
        let exe = base.join("test app.exe");
        let toml = base.join("config.toml");
        let original = "notify = ['my utility', 'arg']\n";
        std::fs::write(&toml, original).unwrap();
        let hooks = base.join("hooks.json");
        let other = json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":"existing"}]}]}});
        std::fs::write(&hooks, other.to_string()).unwrap();
        let mut saved = BTreeMap::new();
        let mut status = TakeoverStatus::default();
        for enable in [true, true, false] {
            let edit = prepare_one(0, &base, &exe, enable, &mut saved, &mut status).unwrap();
            apply(edit.into_iter().collect(), &mut saved, &mut status);
            let doc: Value =
                serde_json::from_str(&std::fs::read_to_string(&hooks).unwrap()).unwrap();
            if enable {
                let groups = doc["hooks"]["Stop"].as_array().unwrap();
                assert_eq!(groups.len(), 2);
                assert!(groups[1]["hooks"][0]["command"]
                    .as_str()
                    .unwrap()
                    .contains("--island-event 0"));
            } else {
                assert_eq!(doc, other);
            }
            assert_eq!(std::fs::read_to_string(&toml).unwrap(), original);
        }
        assert!(status.warnings.is_empty() && saved.is_empty());
        // A machine with only config.toml should create hooks.json on demand
        // and remove that file again when the last callback is disabled.
        std::fs::remove_file(&hooks).unwrap();
        for enable in [true, false] {
            let edit = prepare_one(0, &base, &exe, enable, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            apply(vec![edit], &mut saved, &mut status);
            assert_eq!(hooks.exists(), enable);
            assert_eq!(std::fs::read_to_string(&toml).unwrap(), original);
        }
        assert!(status.warnings.is_empty() && saved.is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn callback_files_install_once_and_undo_only_our_changes() {
        for index in 0..SOURCES.len() {
            let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir(&base).unwrap();
            if index == 3 {
                std::fs::create_dir(base.join("antigravity-cli")).unwrap();
            }
            if index == 2 {
                std::fs::create_dir(base.join("tmp")).unwrap();
            }
            let exe = base.join("test app.exe");
            let mut saved = BTreeMap::new();
            let mut status = TakeoverStatus::default();
            let edit = prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            let path = edit.path.clone();
            apply(vec![edit], &mut saved, &mut status);
            assert!(contents(&path).unwrap().unwrap().contains(EVENT_FLAG));
            assert!(
                prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                    .unwrap()
                    .is_none()
            );
            let edit = prepare_one(index, &base, &exe, false, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            apply(vec![edit], &mut saved, &mut status);
            assert!(saved.is_empty() && !path.exists());
            assert!(status.warnings.is_empty());
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn codex_windows_command_upgrades_in_place_without_reinstalling_deleted_hooks() {
        let mut r = record();
        r.events = true;
        r.exe = r"Z:\build\SysoraEvent.exe".into();
        let new = codex_command(&r.exe).unwrap();
        assert_eq!(new, r"Z:\build\SysoraEvent.exe --island-event 0");
        assert!(codex_command(r"C:\Users\ADMINI~1\AppData\SysoraEvent.exe").is_ok());
        let spaced = codex_command(r"C:\Program Files (x86)\Sysora\SysoraEvent.exe").unwrap();
        assert!(spaced.ends_with(
            r#"cmd.exe /d /c call "C:\Program Files (x86)\Sysora\SysoraEvent.exe" --island-event 0"#
        ));
        assert!(codex_command(r"C:\a&b\SysoraEvent.exe").is_err());
        let old = codex_group(r#""Z:/build/SysoraEvent.exe" --island-event 0"#);
        let other = codex_group("other");
        let mut doc = json!({"hooks":{}});
        for &name in EVENTS[0] {
            doc["hooks"][name] = json!([other, old]);
        }
        let changed = event_config(0, &doc.to_string(), &r, false)
            .unwrap()
            .unwrap();
        let after: Value = serde_json::from_str(&changed).unwrap();
        assert!(event_config(0, &changed, &r, false).unwrap().is_none());
        for &name in EVENTS[0] {
            assert_eq!(after["hooks"][name], json!([other, codex_group(&new)]));
        }
        for source in [changed, doc.to_string()] {
            let removed = event_config(0, &source, &r, true).unwrap().unwrap();
            let restored: Value = serde_json::from_str(&removed).unwrap();
            assert_eq!(restored["hooks"]["Stop"], json!([other]));
        }
        doc["hooks"]["Stop"] = json!([other]);
        assert!(event_config(0, &doc.to_string(), &r, false).is_err());
    }

    #[test]
    fn official_formats_preserve_user_entries_and_later_edits() {
        for index in 0..4 {
            let mut r = record();
            r.events = true;
            r.applied = false;
            r.new_hooks = false;
            let event = if index == 2 {
                "BeforeTool"
            } else {
                "PreToolUse"
            };
            r.existing = vec![event.into()];
            let key = if index == 3 { "sysora-island" } else { "hooks" };
            let mut original = json!({(key):{(event):[{"matcher":"read","hooks":[{"type":"command","command":"other"}]}]}});
            let changed = transform(index, &original.to_string(), &r, false)
                .unwrap()
                .unwrap();
            let mut installed: Value = serde_json::from_str(&changed).unwrap();
            assert!(installed[key][event][1]["hooks"][0]["command"].is_string());
            let first = &installed[key]["SessionStart"][0];
            if index == 3 {
                assert!(first["command"].is_string());
                assert_eq!(installed[key]["PreToolUse"][1]["matcher"], ".*");
            } else {
                assert!(first["hooks"][0]["command"].is_string());
            }
            installed["custom"] = json!(42);
            original["custom"] = json!(42);
            let restored = transform(index, &installed.to_string(), &r, true)
                .unwrap()
                .unwrap();
            assert_eq!(serde_json::from_str::<Value>(&restored).unwrap(), original);
            assert!(transform(index, r#"{"disableAllHooks":true}"#, &r, false).is_err());
        }
    }
}
