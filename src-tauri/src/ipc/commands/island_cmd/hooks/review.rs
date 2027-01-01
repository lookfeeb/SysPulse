//! Read-only status checks. Only a separate native, user-confirmed action
//! can record approvals for the exact bundled helper and known event list.
use super::super::{coding::client_dirs, CodexReview};
use super::{callback_path, codex_command, codex_group, contents, EVENTS};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tauri::Manager;
use toml_edit::{DocumentMut, Item, Table};

struct Plan {
    summary: CodexReview,
    pending: Vec<(&'static str, String, String)>,
    command: String,
}

fn location() -> Option<(PathBuf, PathBuf)> {
    let [base, ..] = client_dirs(&dirs::home_dir()?);
    let exe = callback_path(&std::env::current_exe().ok()?);
    (base.is_absolute() && std::fs::symlink_metadata(&exe).ok()?.is_file()).then_some((base, exe))
}

pub(in crate::ipc::commands::island_cmd) fn codex_review() -> Option<CodexReview> {
    let (base, exe) = location()?;
    Some(snapshot(&base, &exe)?.plan.summary)
}

struct Snapshot {
    hooks: String,
    config: Option<String>,
    plan: Plan,
}

fn snapshot(base: &Path, exe: &Path) -> Option<Snapshot> {
    let path = base.join("hooks.json");
    let hooks = contents(&path).ok()??;
    let config = contents(&base.join("config.toml")).ok()?;
    let plan = review(
        &path,
        &serde_json::from_str(&hooks).ok()?,
        config.as_deref().unwrap_or_default(),
        exe.to_str()?,
    )?;
    Some(Snapshot {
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
    let mut result = CodexReview {
        trusted: 0,
        disabled: 0,
        total: EVENTS[0].len() as u32,
    };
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
            result.disabled += 1;
        } else {
            let hash = fingerprint(&label, &group);
            if state
                .and_then(|s| s.get("trusted_hash"))
                .and_then(toml::Value::as_str)
                == Some(hash.as_str())
            {
                result.trusted += 1;
            } else {
                pending.push((name, key, hash));
            }
        }
    }
    Some(Plan {
        summary: result,
        pending,
        command,
    })
}

fn table<'a>(parent: &'a mut Table, key: &str) -> Option<&'a mut Table> {
    parent
        .entry(key)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
}

fn commit(base: &Path, exe: &Path, before: Snapshot) -> Result<(), String> {
    let changed = "回调或配置已变化，请重新审核";
    let config = base.join("config.toml");
    let mut doc = before
        .config
        .as_deref()
        .unwrap_or_default()
        .parse::<DocumentMut>()
        .map_err(|_| changed)?;
    let states = table(doc.as_table_mut(), "hooks")
        .and_then(|t| table(t, "state"))
        .ok_or("当前配置格式需在 Codex 内审核")?;
    for (_, key, hash) in &before.plan.pending {
        let state = table(states, key).ok_or("无法保留原设置，请在 Codex 内审核")?;
        state["trusted_hash"] = toml_edit::value(hash.clone());
    }
    let output = doc.to_string();
    let latest = snapshot(base, exe).ok_or(changed)?;
    if latest.config != before.config
        || latest.hooks != before.hooks
        || latest.plan.command != before.plan.command
    {
        return Err(changed.into());
    }
    super::atomic_write(&config, &output, "Codex 回调授权")?;
    if !snapshot(base, exe).is_some_and(|s| s.plan.pending.is_empty()) {
        return Err("未能验证授权记录，请重新检查".into());
    }
    Ok(())
}

pub(in crate::ipc::commands::island_cmd) fn confirm(
    window: tauri::WebviewWindow,
) -> Result<bool, String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    let enabled = || {
        let cfg = window
            .state::<crate::app::AppState>()
            .config
            .snapshot()
            .overlay;
        cfg.desktop && cfg.coding_hooks && cfg.coding_notifications && super::selected(&cfg, 0)
    };
    if window.label() != "config" || !enabled() {
        return Err("请先在设置中启用 Codex 回调".into());
    }
    let (base, exe) = location().ok_or("找不到 SysoraEvent.exe")?;
    let before = snapshot(&base, &exe).ok_or("无法核对本程序的回调，请刷新后重试")?;
    if before.plan.pending.is_empty() {
        return Ok(false);
    }
    let names = before
        .plan
        .pending
        .iter()
        .map(|v| v.0)
        .collect::<Vec<_>>()
        .join("、");
    let msg=format!("允许 Codex 在以下 {} 个事件发生时运行本机命令？\n\n{}\n\n{}\n\n回调可接收提示词和工具输入。Sysora 仅向本机灵动岛发送活动摘要。确认将更新 {}，适用于当前用户的所有项目。已禁用的事件保持关闭。",before.plan.pending.len(),before.plan.command,names,base.join("config.toml").display());
    if !window
        .dialog()
        .message(msg)
        .parent(&window)
        .title("Sysora · 审核 Codex 回调")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "信任这些回调".into(),
            "取消".into(),
        ))
        .blocking_show()
    {
        return Ok(false);
    }
    if !enabled() || location() != Some((base.clone(), exe.clone())) {
        return Err("设置已变化，请重新审核".into());
    }
    commit(&base, &exe, before)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::{apply, prepare_one, TakeoverStatus};
    use super::*;
    use std::fs;
    #[test]
    fn review_only_exact_enabled_groups_and_recheck_before_writing() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&base).unwrap();
        let exe = base.join("SysoraEvent.exe");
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
        assert_eq!(review.plan.summary.disabled, 1);
        assert_eq!(fs::read_to_string(&cfg).unwrap(), text);
        fs::write(&cfg, format!("{text}\n# changed")).unwrap();
        assert!(commit(&base, &exe, review).is_err());
        assert!(fs::read_to_string(&cfg).unwrap().ends_with("# changed"));
        commit(&base, &exe, snapshot(&base, &exe).unwrap()).unwrap();
        let current = snapshot(&base, &exe).unwrap();
        assert_eq!(current.plan.summary.trusted, 13);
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
