//! Register only the built-in per-user Codex events for the helper beside
//! the running application. Neither a WebView nor a client supplies the command.
use super::super::coding::client_dirs;
use super::{callback_path, codex_command, codex_group, contents, TakeoverStatus, EVENTS};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};
use toml_edit::{DocumentMut, Item, Table};

struct Plan {
    disabled: bool,
    pending: Vec<(String, String)>,
}

#[derive(Default)]
pub(in crate::ipc::commands::island_cmd) struct CodexRegistration {
    checked: Option<(PathBuf, SystemTime, SystemTime)>,
}

impl CodexRegistration {
    pub(in crate::ipc::commands::island_cmd) fn sync(
        &mut self,
        home: &Path,
        app: &Path,
        status: &mut TakeoverStatus,
    ) {
        if !status.hooks.iter().any(|client| client == "Codex") {
            self.checked = None;
            return;
        }
        let [base, ..] = client_dirs(home);
        let exe = callback_path(app);
        let revision = || {
            Some((
                base.clone(),
                std::fs::symlink_metadata(base.join("hooks.json"))
                    .ok()?
                    .modified()
                    .ok()?,
                std::fs::symlink_metadata(base.join("config.toml"))
                    .ok()?
                    .modified()
                    .ok()?,
            ))
        };
        let current = revision();
        if current.is_some() && self.checked == current {
            return;
        }
        self.checked = None;
        let Some(before) = snapshot(&base, &exe) else {
            status
                .warnings
                .push("无法核对 Codex 本机回调，已保留原有授权".into());
            return;
        };
        if before.plan.pending.is_empty() && before.cleaned.is_none() {
            self.checked = current;
        } else if let Err(error) = commit(&base, &exe, before) {
            status.warnings.push(error);
        }
    }
}

struct Snapshot {
    hooks: String,
    config: Option<String>,
    plan: Plan,
    cleaned: Option<String>,
}

fn snapshot(base: &Path, exe: &Path) -> Option<Snapshot> {
    if !base.is_absolute()
        || !exe.is_absolute()
        || exe.file_name()? != "SysoraEvent.exe"
        || !std::fs::symlink_metadata(exe).ok()?.is_file()
    {
        return None;
    }
    let path = base.join("hooks.json");
    let hooks = contents(&path).ok()??;
    let config = contents(&base.join("config.toml")).ok()?;
    let mut plan = review(
        &path,
        &serde_json::from_str(&hooks).ok()?,
        config.as_deref().unwrap_or_default(),
        exe.to_str()?,
    )?;
    let mut cleaned = None;
    if !plan.disabled {
        if let Some(text) = super::migration::cleanup(0, &hooks, exe.to_str()?) {
            let next = review(
                &path,
                &serde_json::from_str(&text).ok()?,
                config.as_deref().unwrap_or_default(),
                exe.to_str()?,
            )?;
            if !next.disabled {
                plan = next;
                cleaned = Some(text);
            }
        }
    }
    Some(Snapshot {
        cleaned,
        hooks,
        config,
        plan,
    })
}

// Same normalized command shape as Codex hooks/engine/discovery.rs and
// config/fingerprint.rs. Only compare exact Sysora groups. An approval in
// the same slot for a previous command must not count as a current approval.
fn fingerprint(label: &str, group: &Value) -> String {
    let mut identity = group.clone();
    identity["event_name"] = json!(label);
    identity["hooks"][0]["async"] = json!(false);
    identity.sort_all_objects();
    format!(
        "sha256:{:x}",
        Sha256::digest(identity.to_string().as_bytes())
    )
}

fn review(path: &Path, doc: &Value, config: &str, exe: &str) -> Option<Plan> {
    if doc["disableAllHooks"] == true || doc["tools"]["enableHooks"] == false {
        return None;
    }
    let mut pending = vec![];
    let config = config.parse::<toml::Table>().ok()?;
    let disabled = config
        .get("features")
        .and_then(|v| v.get("hooks"))
        .and_then(toml::Value::as_bool)
        == Some(false);
    let states = config.get("hooks").and_then(|v| v.get("state"));
    let command = codex_command(exe).ok()?;
    let group = codex_group(&command);
    let mut any_disabled = disabled;
    for &name in EVENTS[0] {
        let slot = doc["hooks"][name]
            .as_array()?
            .iter()
            .position(|g| *g == group)?;
        let mut label = String::new();
        for ch in name.chars() {
            if ch.is_ascii_uppercase() && !label.is_empty() {
                label.push('_');
            }
            label.push(ch.to_ascii_lowercase());
        }
        let key = format!("{}:{label}:{slot}:0", path.display());
        let state = states.and_then(|v| v.get(&key));
        if disabled
            || state
                .and_then(|v| v.get("enabled"))
                .and_then(toml::Value::as_bool)
                == Some(false)
        {
            any_disabled = true;
        } else {
            let hash = fingerprint(&label, &group);
            if state
                .and_then(|s| s.get("trusted_hash"))
                .and_then(toml::Value::as_str)
                != Some(hash.as_str())
            {
                pending.push((key, hash));
            }
        }
    }
    Some(Plan {
        disabled: any_disabled,
        pending,
    })
}

fn table<'a>(parent: &'a mut Table, key: &str) -> Option<&'a mut Table> {
    parent
        .entry(key)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
}

fn commit(base: &Path, exe: &Path, before: Snapshot) -> Result<(), String> {
    let changed = "Codex 配置已变动，稍后自动重试";
    let config = base.join("config.toml");
    let mut doc = before
        .config
        .as_deref()
        .unwrap_or_default()
        .parse::<DocumentMut>()
        .map_err(|_| changed)?;
    let states = table(doc.as_table_mut(), "hooks")
        .and_then(|t| table(t, "state"))
        .ok_or("Codex 配置格式不兼容，保留原配置")?;
    for (key, hash) in &before.plan.pending {
        let state = table(states, key).ok_or("无法保留 Codex 原设置，已跳过")?;
        state["trusted_hash"] = toml_edit::value(hash.clone());
    }
    let output = doc.to_string();
    let latest = snapshot(base, exe).ok_or(changed)?;
    if latest.config != before.config
        || latest.hooks != before.hooks
        || latest.plan.pending != before.plan.pending
        || latest.cleaned != before.cleaned
    {
        return Err(changed.into());
    }
    let hooks = base.join("hooks.json");
    if let Some(text) = &before.cleaned {
        super::atomic_write(&hooks, text, "清理失效的 Codex 回调")?;
    }
    // A client may save its settings while we are removing a duplicate.
    let written = if contents(&config).ok().as_ref() != Some(&before.config)
        || contents(&hooks).ok().flatten().as_ref()
            != Some(before.cleaned.as_ref().unwrap_or(&before.hooks))
    {
        Err(changed.to_owned())
    } else if before.plan.pending.is_empty() {
        Ok(())
    } else {
        super::atomic_write(&config, &output, "Codex 回调授权")
    };
    if let Err(error) = written {
        if before.cleaned.is_some() && contents(&hooks).ok() == Some(before.cleaned) {
            super::atomic_write(&hooks, &before.hooks, "还原 Codex 回调")?;
        }
        return Err(error);
    }
    if !snapshot(base, exe).is_some_and(|s| s.plan.pending.is_empty()) {
        return Err("未能验证 Codex 回调，稍后自动重试".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{apply, prepare_one, TakeoverStatus};
    use super::*;
    use std::fs;
    #[test]
    fn cleanup_preserves_disabled_slots_and_existing_approvals() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&base).unwrap();
        let exe = base.join("SysoraEvent.exe");
        fs::write(&exe, []).unwrap();
        let old = base.join("debug").join("SysoraEvent.exe");
        let mut doc = json!({});
        for &name in EVENTS[0] {
            doc["hooks"][name] = json!([{"custom":"keep"},codex_group(&codex_command(old.to_str().unwrap()).unwrap()),codex_group(&codex_command(exe.to_str().unwrap()).unwrap())]);
        }
        let path = base.join("hooks.json");
        let cfg = base.join("config.toml");
        fs::write(&path, doc.to_string()).unwrap();
        fs::write(
            &cfg,
            format!(
                "[hooks.state.'{}:stop:1:0']\nenabled=false\n",
                path.display()
            ),
        )
        .unwrap();
        assert!(snapshot(&base, &exe).unwrap().cleaned.is_none());
        fs::write(&cfg, "# keep").unwrap();
        let proposed = snapshot(&base, &exe).unwrap();
        assert!(proposed.cleaned.is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), doc.to_string());
        commit(&base, &exe, proposed).unwrap();
        let result = snapshot(&base, &exe).unwrap();
        assert!(result.plan.pending.is_empty());
        assert!(result.cleaned.is_none());
        let clean: Value = serde_json::from_str(&result.hooks).unwrap();
        assert_eq!(
            clean["hooks"]["Stop"],
            json!([{"custom":"keep"},doc["hooks"]["Stop"][2]])
        );
        // A duplicate reappearing before an already approved slot should
        // only require cleanup. Do not rewrite the user's TOML.
        let approved = fs::read(&cfg).unwrap();
        fs::write(&path, doc.to_string()).unwrap();
        let cleanup = snapshot(&base, &exe).unwrap();
        assert!(cleanup.plan.pending.is_empty() && cleanup.cleaned.is_some());
        commit(&base, &exe, cleanup).unwrap();
        assert_eq!(fs::read(&cfg).unwrap(), approved);
        assert_eq!(fs::read_to_string(&path).unwrap(), result.hooks);
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn globally_disabled_codex_keeps_config_and_receives_no_approvals() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(base.join(".codex")).unwrap();
        let exe = base.join("SysoraEvent.exe");
        fs::write(&exe, []).unwrap();
        let codex = base.join(".codex");
        let mut saved = Default::default();
        let mut status = TakeoverStatus::default();
        let change = prepare_one(0, &codex, &exe, true, &mut saved, &mut status)
            .unwrap()
            .unwrap();
        apply(vec![change], &mut saved, &mut status);
        let config = codex.join("config.toml");
        let disabled = "[features]\nhooks = false\n[hooks.state.other]\ntrusted_hash = 'other'\n";
        fs::write(&config, disabled).unwrap();
        let mut registration = CodexRegistration::default();
        registration.sync(&base, &base.join("Sysora.exe"), &mut status);
        assert!(status.warnings.is_empty());
        assert_eq!(fs::read_to_string(config).unwrap(), disabled);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn review_only_exact_enabled_groups_and_recheck_before_writing() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&base).unwrap();
        let exe = base.join("SysoraEvent.exe");
        fs::write(&exe, []).unwrap();
        let path = base.join("hooks.json");
        let cfg = base.join("config.toml");
        fs::write(
            &path,
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"other"}]}]}}"#,
        )
        .unwrap();
        let mut saved = Default::default();
        let mut status = TakeoverStatus::default();
        let change = prepare_one(0, &base, &exe, true, &mut saved, &mut status)
            .unwrap()
            .unwrap();
        apply(vec![change], &mut saved, &mut status);
        let text=format!("# preserve\n[hooks.state.'{}:stop:1:0']\nenabled = false\n[hooks.state.'other']\ntrusted_hash = 'previous'\n",path.display());
        fs::write(&cfg, &text).unwrap();
        let review = snapshot(&base, &exe).unwrap();
        assert_eq!(review.plan.pending.len(), EVENTS[0].len() - 1);
        assert!(review.plan.disabled);
        assert_eq!(fs::read_to_string(&cfg).unwrap(), text);
        fs::write(&cfg, format!("{text}\n# changed")).unwrap();
        assert!(commit(&base, &exe, review).is_err());
        assert!(fs::read_to_string(&cfg).unwrap().ends_with("# changed"));
        commit(&base, &exe, snapshot(&base, &exe).unwrap()).unwrap();
        let current = snapshot(&base, &exe).unwrap();
        assert!(current.plan.disabled);
        assert!(current.plan.pending.is_empty());
        assert!(current
            .config
            .as_ref()
            .unwrap()
            .contains("trusted_hash = 'previous'"));
        assert!(current.config.as_ref().unwrap().contains("enabled = false"));
        fs::write(
            &path,
            current.hooks.replace("SysoraEvent.exe", "changed.exe"),
        )
        .unwrap();
        assert!(snapshot(&base, &exe).is_none());
        assert!(commit(&base, &exe, current).is_err());
        fs::remove_dir_all(base).unwrap();
    }
}
