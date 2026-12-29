//! Optional native completion callbacks. The child process never starts Tauri
//! or forwards prompts, command arguments or stdin to the desktop app.
use super::TakeoverStatus;
use crate::ai::backend::utils::fs::atomic_write;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        },
    },
};

const SOURCES: [(&str, &str); 3] = [
    ("Codex", "notify"),
    ("Claude Code", "Stop"),
    ("Gemini CLI", "AfterAgent"),
];
const FLAG: &str = "--island-complete";

fn event_name(index: usize) -> HSTRING {
    HSTRING::from(format!(r"Local\SysPulse.IslandComplete.{index}"))
}
pub(crate) fn handle_signal() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return false;
    }
    if let Some(index) = args
        .next()
        .and_then(|s| s.to_str()?.parse::<usize>().ok())
        .filter(|i| *i < SOURCES.len())
    {
        if index != 0 || args.next().as_deref() == Some(std::ffi::OsStr::new("--stop")) {
            // Stop and AfterAgent hooks write a JSON request to the pipe. Drain it
            // without storing its contents or waiting on an interactive console.
            use std::io::{self, IsTerminal, Write};
            let mut input = io::stdin().lock();
            if !input.is_terminal() {
                let _ = io::copy(&mut input, &mut io::sink());
            }
            let _ = writeln!(io::stdout().lock(), "{{}}");
        }
        send(&event_name(index));
    }
    true
}

fn send(name: &HSTRING) {
    unsafe {
        if let Ok(signal) = OpenEventW(EVENT_MODIFY_STATE, false, name) {
            let _ = SetEvent(signal);
            let _ = CloseHandle(signal);
        }
    }
}

pub(super) struct Signal(usize, HANDLE);
impl Signal {
    pub(super) fn listen() -> Vec<Self> {
        (0..SOURCES.len())
            .filter_map(|i| unsafe {
                CreateEventW(None, false, false, &event_name(i))
                    .ok()
                    .map(|h| Self(i, h))
            })
            .collect()
    }
    pub(super) fn take(&self) -> Option<&'static str> {
        (unsafe { WaitForSingleObject(self.1, 0) } == WAIT_OBJECT_0).then_some(SOURCES[self.0].0)
    }
}
impl Drop for Signal {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.1);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(super) struct Installed {
    #[serde(default)]
    applied: bool,
    #[serde(default)]
    codex_stop: bool,
    exe: String,
    absent: bool,
    new_hooks: bool,
    new_event: bool,
    home: PathBuf,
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
    let (name, event) = SOURCES[index];
    if !enable && !saved.contains_key(name) {
        return Ok(None);
    }
    if !base.is_absolute() || !exe.is_absolute() {
        return Err(());
    }
    let prior = saved.get(name);
    if !base.is_dir() && prior.is_none() {
        return Ok(None);
    }
    let mut path = base.join(if index == 0 {
        "config.toml"
    } else {
        "settings.json"
    });
    // Codex's notify is a single command. If occupied, add a separate Stop
    // group instead. Always undo using the same file, even if notify changed.
    let codex_stop = if let Some(old) = prior {
        old.codex_stop
    } else if index == 0 {
        let text = contents(&path)?.unwrap_or_default();
        let doc = text.parse::<toml_edit::DocumentMut>().map_err(|_| ())?;
        doc.contains_key("notify")
    } else {
        false
    };
    if codex_stop {
        path = base.join("hooks.json");
    }
    let event = if codex_stop { "Stop" } else { event };
    let before = contents(&path)?;
    let source = before
        .as_deref()
        .unwrap_or(if index == 0 && !codex_stop { "" } else { "{}" });
    let json = serde_json::from_str::<Value>(source).unwrap_or(Value::Null);
    let record = prior.cloned().unwrap_or(Installed {
        applied: false,
        codex_stop,
        exe: exe.to_str().ok_or(())?.into(),
        home: base.to_owned(),
        absent: before.is_none(),
        new_hooks: json.get("hooks").is_none(),
        new_event: json["hooks"].get(event).is_none(),
    });
    if base != record.home {
        return Err(());
    }
    let remove = !enable || Path::new(&record.exe) != exe;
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
    // Respect removal of a previously installed callback by the user.
    if record.applied && !remove {
        return Err(());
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

pub(super) fn prepare(
    home: &Path,
    exe: &Path,
    enable: bool,
    saved: &mut BTreeMap<String, Installed>,
    status: &mut TakeoverStatus,
) -> Vec<Edit> {
    if !enable && saved.is_empty() {
        return vec![];
    }
    let dirs = super::coding::client_dirs(home);
    let mut edits = vec![];
    for (i, base) in dirs.iter().enumerate() {
        match prepare_one(i, base, exe, enable, saved, status) {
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
                Some(s) => atomic_write(&edit.path, &s, "完成回调").is_ok(),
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
    #[test]
    fn completion_signal_resets_after_delivery() {
        let name = HSTRING::from(format!(r"Local\SysPulse.Test.{}", uuid::Uuid::new_v4()));
        let s = Signal(1, unsafe {
            CreateEventW(None, false, false, &name).unwrap()
        });
        assert_eq!(s.take(), None);
        send(&name);
        assert_eq!(s.take(), Some("Claude Code"));
        assert_eq!(s.take(), None);
    }

    fn record() -> Installed {
        Installed {
            applied: true,
            codex_stop: false,
            exe: r"C:\Program Files\SysPulse\syspulse.exe".into(),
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
                    .contains("--island-complete 0 --stop"));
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
            let exe = base.join("test app.exe");
            let mut saved = BTreeMap::new();
            let mut status = TakeoverStatus::default();
            let edit = prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            let path = edit.path.clone();
            apply(vec![edit], &mut saved, &mut status);
            assert!(contents(&path).unwrap().unwrap().contains(FLAG));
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
            std::fs::remove_dir(base).unwrap();
        }
    }
}
