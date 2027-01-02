//! Journal live tray visibility and current-user shell preferences before
//! changing them, including absent values. Never restart Explorer.
mod guardian;
use super::*;
use crate::ai::backend::utils::fs::atomic_write;
use crate::config::OverlayConfig;
pub(crate) use guardian::handle_guardian;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
    time::Duration,
};
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE},
};
use windows::{
    core::GUID,
    Win32::UI::Shell::{
        Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_GUID, NIF_STATE, NIM_MODIFY, NIS_HIDDEN,
        NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    },
};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
    RegKey,
};

const TRAY: &str = r"Control Panel\NotifyIconSettings";
const BANNERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
const PROMOTED: &str = "IsPromoted";
const BANNER: &str = "ShowBanner";

#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Journal {
    tray: BTreeMap<String, Original>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    promoting: Option<String>,
    banners: BTreeMap<String, Original>,
    #[serde(default)]
    hooks: BTreeMap<String, hooks::Installed>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Original {
    owner: String,
    value: Option<u32>,
    #[serde(default)]
    applied: bool,
    // Only record icons seen with a nonempty rectangle before our first hide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hidden_guid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hidden_window: Option<WindowIcon>,
}

fn icon_guid(key: &RegKey) -> Option<uuid::Uuid> {
    let raw: String = key.get_value("IconGuid").ok()?;
    uuid::Uuid::parse_str(&raw).ok().filter(|g| !g.is_nil())
}

// Non-GUID registrations use a process-owned callback window and a numeric
// ID. Bind the recovery record to that process instance, not just a reusable HWND.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WindowIcon {
    hwnd: isize,
    pid: u32,
    started: u64,
    uid: u32,
}

#[derive(Clone, Copy)]
enum TrayIcon {
    Guid(uuid::Uuid),
    Window(WindowIcon),
}

impl From<uuid::Uuid> for TrayIcon {
    fn from(value: uuid::Uuid) -> Self {
        Self::Guid(value)
    }
}

impl TrayIcon {
    fn identifier(self) -> NOTIFYICONIDENTIFIER {
        let mut ident = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            ..Default::default()
        };
        match self {
            Self::Guid(guid) => ident.guidItem = GUID::from_u128(guid.as_u128()),
            Self::Window(icon) => {
                ident.hWnd = HWND(icon.hwnd as _);
                ident.uID = icon.uid;
            }
        }
        ident
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn process_snapshot() -> sysinfo::System {
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    system
}

fn owner_start(system: &sysinfo::System, pid: u32, owner: &str) -> Option<u64> {
    let process = system.process(sysinfo::Pid::from_u32(pid))?;
    (process.name().to_string_lossy().eq_ignore_ascii_case(owner) && process.start_time() != 0)
        .then_some(process.start_time())
}

fn resolve_window(system: &sysinfo::System, owner: &str, uid: u32) -> Option<WindowIcon> {
    unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> BOOL {
        let windows = &mut *(param.0 as *mut Vec<HWND>);
        windows.push(hwnd);
        BOOL(1)
    }
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(collect), LPARAM(&mut windows as *mut _ as isize)).ok()?;
    }
    let mut found = None;
    let mut consider = |hwnd: HWND| {
        let pid = window_pid(hwnd);
        if let Some(started) = owner_start(system, pid, owner) {
            let icon = WindowIcon {
                hwnd: hwnd.0 as isize,
                pid,
                started,
                uid,
            };
            if icon_hidden(TrayIcon::Window(icon)).is_some() {
                if found.is_some() {
                    return None;
                }
                found = Some(icon);
            }
        }
        Some(())
    };
    for hwnd in windows {
        consider(hwnd)?;
    }
    // Some clients register a message-only window, omitted by EnumWindows.
    let mut previous = HWND::default();
    for _ in 0..4096 {
        let Ok(hwnd) = (unsafe { FindWindowExW(HWND_MESSAGE, previous, None, None) }) else {
            break;
        };
        consider(hwnd)?;
        previous = hwnd;
    }
    found
}

// A folded icon still has a rectangle (the overflow button). A hidden icon
// returns S_FALSE with an empty rectangle. Missing registrations return Err.
fn icon_hidden(icon: impl Into<TrayIcon>) -> Option<bool> {
    let ident = icon.into().identifier();
    let r = unsafe { Shell_NotifyIconGetRect(&ident) }.ok()?;
    Some(r.right <= r.left || r.bottom <= r.top)
}

fn set_hidden(icon: impl Into<TrayIcon>, hidden: bool) -> bool {
    let icon = icon.into();
    let ident = icon.identifier();
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        guidItem: ident.guidItem,
        hWnd: ident.hWnd,
        uID: ident.uID,
        uFlags: if matches!(icon, TrayIcon::Guid(_)) {
            NIF_GUID | NIF_STATE
        } else {
            NIF_STATE
        },
        dwStateMask: NIS_HIDDEN,
        dwState: if hidden {
            NIS_HIDDEN
        } else {
            Default::default()
        },
        ..Default::default()
    };
    // Change only the hidden flag. Leave the registration, icon and callback intact.
    if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        return false;
    }
    // Explorer may report the old bounds briefly after accepting the change.
    for delay in [0, 16, 32, 64, 96] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        if icon_hidden(icon) == Some(hidden) {
            return true;
        }
    }
    false
}

fn registered_icon(root: &RegKey, name: &str, original: &Original) -> io::Result<Option<TrayIcon>> {
    if !direct_child(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let key = match root.open_subkey(name) {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if tray_id(&key).as_ref() != Some(&original.owner) {
        return Ok(None);
    }
    if let Some(guid) = original
        .hidden_guid
        .as_deref()
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
    {
        return Ok((icon_guid(&key) == Some(guid)).then_some(TrayIcon::Guid(guid)));
    }
    let Some(window) = original.hidden_window else {
        return Ok(None);
    };
    if icon_guid(&key).is_some()
        || read(&key, "UID")? != Some(window.uid)
        || window_pid(HWND(window.hwnd as _)) != window.pid
        || owner_start(&process_snapshot(), window.pid, &original.owner) != Some(window.started)
    {
        return Ok(None);
    }
    Ok(Some(TrayIcon::Window(window)))
}

fn update_icon(root: &RegKey, name: &str, original: &Original, hide: bool) -> bool {
    if original.hidden_guid.is_none() && original.hidden_window.is_none() {
        return !hide;
    }
    let icon = match registered_icon(root, name, original) {
        Ok(Some(icon)) => icon,
        Ok(None) => return !hide,
        Err(_) => return false,
    };
    match icon_hidden(icon) {
        None => !hide, // The application exited. There is no live state to undo.
        Some(current) => current == hide || set_hidden(icon, hide),
    }
}

// The collapsed overflow flyout has no accessible children. Expose only
// our hidden icon on the main taskbar for the shell callback. Journal the
// temporary promotion before touching Explorer so a crash is recoverable.
fn restore_promotion(root: &RegKey, journal: &Journal) -> bool {
    let Some(name) = &journal.promoting else {
        return true;
    };
    let Some(original) = journal.tray.get(name) else {
        return false;
    };
    if !direct_child(name) || !original.applied {
        return false;
    }
    let key = match root.open_subkey_with_flags(name, KEY_READ | KEY_SET_VALUE) {
        Ok(key) => key,
        Err(e) => return e.kind() == io::ErrorKind::NotFound,
    };
    if tray_id(&key).as_ref() != Some(&original.owner) {
        return true;
    }
    match read(&key, PROMOTED) {
        Ok(Some(1)) => key.set_value(PROMOTED, &0u32).is_ok(),
        Ok(_) => true,
        Err(_) => false,
    }
}

struct Reveal<'a> {
    root: &'a RegKey,
    file: &'a Path,
    records: &'a Journal,
    name: &'a str,
}
impl Drop for Reveal<'_> {
    fn drop(&mut self) {
        if !update_icon(self.root, self.name, &self.records.tray[self.name], true) {
            tracing::warn!("tray icon could not be re-hidden; next sync will retry");
        }
        if !restore_promotion(self.root, self.records) {
            tracing::warn!("tray preference restore deferred to next sync");
            return;
        }
        let mut clean = self.records.clone();
        clean.promoting = None;
        if persist_journal(self.file, &clean).is_err() {
            tracing::warn!("tray recovery checkpoint will be retried");
        }
    }
}

#[cfg(test)]
pub(super) fn test_invoke_hidden(id: &str, invoke: impl FnOnce() -> bool) -> bool {
    let root = RegKey::predef(HKEY_CURRENT_USER).open_subkey(TRAY).unwrap();
    let file = crate::paths::data_local_dir().join("island-restore.json");
    let result = with_revealed_icon(&root, &file, id, invoke);
    let records: Journal = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(records.tray.iter().any(|(name, r)| r.owner == id
        && registered_icon(&root, name, r)
            .ok()
            .flatten()
            .and_then(icon_hidden)
            == Some(true)));
    result
}

fn with_revealed_icon(
    root: &RegKey,
    journal: &Path,
    id: &str,
    invoke: impl FnOnce() -> bool,
) -> bool {
    let Some(records) = std::fs::read(journal)
        .ok()
        .and_then(|data| serde_json::from_slice::<Journal>(&data).ok())
    else {
        return false;
    };
    if records.promoting.is_some() {
        return false;
    }
    for (name, original) in &records.tray {
        if original.owner != id || !original.applied {
            continue;
        }
        let Ok(Some(icon)) = registered_icon(root, name, original) else {
            continue;
        };
        if icon_hidden(icon) != Some(true) {
            continue;
        }
        let Ok(key) = root.open_subkey_with_flags(name, KEY_READ | KEY_SET_VALUE) else {
            continue;
        };
        if !matches!(read(&key, PROMOTED), Ok(Some(0))) {
            continue;
        }
        let mut pending = records.clone();
        pending.promoting = Some(name.clone());
        if persist_journal(journal, &pending).is_err() {
            return false;
        }
        if !matches!(read(&key, PROMOTED), Ok(Some(0))) || key.set_value(PROMOTED, &1u32).is_err() {
            let _ = persist_journal(journal, &records);
            return false;
        }
        let _restore = Reveal {
            root,
            file: journal,
            records: &pending,
            name,
        };
        return set_hidden(icon, false) && invoke();
    }
    false
}

pub(super) fn invoke_tray(app: &AppHandle, id: &str, invoke: impl FnOnce() -> bool) -> bool {
    // Serialize with reconciliation, unpin and shutdown, including the re-hide.
    let state = app.state::<State>();
    let mut runtime = state.lock();
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if runtime.stopped
        || crate::app::is_shutting_down()
        || !cfg.desktop
        || !cfg.tray_pins.iter().any(|pin| pin == id)
    {
        return false;
    }
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(TRAY) else {
        return false;
    };
    // Only retry existing shell buttons if there is no managed hidden registration.
    let mut action = Some(invoke);
    let invoked = manages_icon(&cfg, id)
        && runtime.protection.ready()
        && with_revealed_icon(&root, &runtime.store.file, id, || action.take().unwrap()());
    invoked || action.is_some_and(|run| run())
}

fn read(key: &RegKey, name: &str) -> io::Result<Option<u32>> {
    match key.get_value(name) {
        Ok(n) => Ok(Some(n)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn tray_id(key: &RegKey) -> Option<String> {
    let path: String = key.get_value("ExecutablePath").ok()?;
    let id = Path::new(&path).file_name()?.to_str()?.to_lowercase();
    (id.ends_with(".exe") && !crate::is_self_exe(&id)).then_some(id)
}

fn eligible(key: &RegKey) -> bool {
    matches!(read(key, "Enabled"), Ok(None | Some(1)))
        && matches!(read(key, "ShowInActionCenter"), Ok(None | Some(1)))
}

struct Plan {
    desired: BTreeMap<String, String>,
    undo: Vec<String>,
    errors: usize,
}
fn direct_child(s: &str) -> bool {
    !s.is_empty() && !s.contains(['\\', '/', '\0'])
}

fn plan(
    root: &RegKey,
    field: &str,
    cfg: &OverlayConfig,
    enabled: bool,
    saved: &mut BTreeMap<String, Original>,
) -> Plan {
    let mut p = Plan {
        desired: BTreeMap::new(),
        undo: vec![],
        errors: 0,
    };
    let mut processes = None;
    if enabled {
        for item in root.enum_keys() {
            let Ok(name) = item else {
                p.errors += 1;
                continue;
            };
            if !direct_child(&name) {
                continue;
            }
            let Ok(key) = root.open_subkey(&name) else {
                p.errors += 1;
                continue;
            };
            let owner = if field == PROMOTED {
                let Some(id) = tray_id(&key).filter(|id| manages_icon(cfg, id)) else {
                    continue;
                };
                id
            } else {
                if !eligible(&key) {
                    continue;
                }
                name.clone()
            };
            let Ok(value) = read(&key, field) else {
                p.errors += 1;
                continue;
            };
            if !matches!(value, None | Some(0 | 1)) {
                p.errors += 1;
                continue;
            }
            // Don't fight a manual change made after takeover.
            if let Some(old) = saved.get(&name) {
                if old.owner != owner {
                    p.errors += 1;
                    continue;
                }
            } else {
                saved.insert(
                    name.clone(),
                    Original {
                        owner: owner.clone(),
                        value,
                        applied: value == Some(0),
                        hidden_guid: None,
                        hidden_window: None,
                    },
                );
            }
            if field == PROMOTED {
                let record = saved.get_mut(&name).unwrap();
                if let Some(guid) = icon_guid(&key) {
                    if icon_hidden(guid) == Some(false) {
                        record.hidden_guid = Some(guid.to_string());
                        record.hidden_window = None;
                    }
                } else if let Ok(Some(uid)) = read(&key, "UID") {
                    let system = processes.get_or_insert_with(process_snapshot);
                    let known = record.hidden_window.filter(|w| {
                        w.uid == uid
                            && owner_start(system, w.pid, &owner) == Some(w.started)
                            && window_pid(HWND(w.hwnd as _)) == w.pid
                            && icon_hidden(TrayIcon::Window(*w)).is_some()
                    });
                    if known.is_none() {
                        if let Some(window) = resolve_window(system, &owner, uid) {
                            if icon_hidden(TrayIcon::Window(window)) == Some(false) {
                                record.hidden_guid = None;
                                record.hidden_window = Some(window);
                            }
                        }
                    }
                }
            }
            p.desired.insert(name, owner);
        }
    }
    p.undo = saved
        .keys()
        .filter(|name| !p.desired.contains_key(*name))
        .cloned()
        .collect();
    p
}

fn set_if_unchanged(
    root: &RegKey,
    name: &str,
    field: &str,
    original: &Original,
    restore: bool,
) -> io::Result<bool> {
    if !direct_child(name) || !matches!(original.value, None | Some(0 | 1)) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let key = match root.open_subkey_with_flags(name, KEY_READ | KEY_SET_VALUE) {
        Err(e) if restore && e.kind() == io::ErrorKind::NotFound => return Ok(true),
        other => other?,
    };
    if field == PROMOTED && tray_id(&key).as_ref() != Some(&original.owner) {
        return Ok(restore);
    }
    let current = read(&key, field)?;
    let (expected, target) = if restore {
        (Some(0), original.value)
    } else {
        (original.value, Some(0))
    };
    if current == target {
        return Ok(true);
    }
    if current != expected {
        return Ok(restore);
    }
    match target {
        Some(n) => key.set_value(field, &n)?,
        None => key.delete_value(field)?,
    }
    Ok(read(&key, field)? == target)
}

fn apply(
    root: &RegKey,
    field: &str,
    plan: Plan,
    saved: &mut BTreeMap<String, Original>,
    status: &mut TakeoverStatus,
) {
    let mut failures = plan.errors;
    let mut accepted = BTreeSet::new();
    let mut rejected = BTreeSet::new();
    let mut not_hidden = BTreeSet::new();
    for name in plan.undo {
        let restored = saved[&name].value == Some(0)
            || set_if_unchanged(root, &name, field, &saved[&name], true).unwrap_or(false);
        let shown = field != PROMOTED || update_icon(root, &name, &saved[&name], false);
        if restored && shown {
            saved.remove(&name);
        } else {
            failures += 1;
        }
    }
    for (name, id) in plan.desired {
        let ok = match saved.get_mut(&name) {
            Some(original) if !original.applied => {
                original.applied =
                    set_if_unchanged(root, &name, field, original, false).unwrap_or(false);
                original.applied
            }
            _ => root
                .open_subkey(&name)
                .and_then(|key| read(&key, field))
                .is_ok_and(|v| v == Some(0)),
        };
        if ok {
            if field == PROMOTED && !update_icon(root, &name, &saved[&name], true) {
                not_hidden.insert(id.clone());
            }
            accepted.insert(id);
        } else {
            rejected.insert(id);
            failures += 1;
        }
    }
    if field == PROMOTED {
        status.folded = accepted.difference(&rejected).cloned().collect();
        status.hidden = status
            .folded
            .iter()
            .filter(|id| !not_hidden.contains(*id))
            .cloned()
            .collect();
    } else {
        status.banners = accepted.len() as u32;
    }
    if failures > 0 {
        let label = if field == PROMOTED {
            "托盘"
        } else {
            "横幅"
        };
        status.warnings.push(format!(
            "{label}有 {failures} 项未能应用或恢复，已保留手动更改"
        ));
    }
}

struct Store {
    file: PathBuf,
    home: PathBuf,
    exe: PathBuf,
}

fn manages_icon(cfg: &OverlayConfig, id: &str) -> bool {
    cfg.desktop
        && cfg.fold_tray
        && !crate::is_self_exe(id)
        && cfg.tray_pins.iter().any(|pin| pin == id)
        && !cfg.keep_tray_icons.iter().any(|pin| pin == id)
}
fn fold_enabled(cfg: &OverlayConfig) -> bool {
    cfg.tray_pins.iter().any(|id| manages_icon(cfg, id))
}
fn banners_enabled(cfg: &OverlayConfig) -> bool {
    cfg.desktop && cfg.windows_notifications && cfg.manage_banners
}
fn hooks_enabled(cfg: &OverlayConfig) -> [bool; 5] {
    [cfg.desktop; 5]
}

fn persist_journal(file: &Path, j: &Journal) -> Result<(), String> {
    atomic_write(
        file,
        &serde_json::to_string(j).map_err(|e| e.to_string())?,
        "灵动岛恢复记录",
    )
}

impl Store {
    fn local() -> Self {
        Self {
            file: crate::paths::data_local_dir().join("island-restore.json"),
            home: dirs::home_dir().unwrap_or_default(),
            exe: std::env::current_exe().unwrap_or_default(),
        }
    }

    fn persist(&self, j: &Journal) -> Result<(), String> {
        persist_journal(&self.file, j)
    }

    fn reconcile(
        &self,
        registry: &RegKey,
        cfg: &OverlayConfig,
        healthy: bool,
    ) -> Result<TakeoverStatus, String> {
        self.reconcile_with_hooks(registry, cfg, healthy, Some(hooks_enabled(cfg)))
    }

    fn restore_shell(&self, registry: &RegKey) -> Result<TakeoverStatus, String> {
        // Keep callbacks across orderly shutdown and crash recovery.
        self.reconcile_with_hooks(registry, &OverlayConfig::default(), false, None)
    }

    fn reconcile_with_hooks(
        &self,
        registry: &RegKey,
        cfg: &OverlayConfig,
        healthy: bool,
        hooks_enabled: Option<[bool; 5]>,
    ) -> Result<TakeoverStatus, String> {
        let mut status = TakeoverStatus::default();
        let before: Journal = match std::fs::read(&self.file) {
            Ok(data) => {
                serde_json::from_slice(&data).map_err(|_| "恢复记录损坏，暂停更改系统设置")?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Journal::default(),
            Err(_) => return Err("无法读取灵动岛恢复记录".into()),
        };
        let mut j = before.clone();
        if j.promoting.is_some() {
            let root = registry.open_subkey(TRAY).map_err(|_| "无法读取托盘设置")?;
            if !restore_promotion(&root, &j) {
                return Err("无法还原临时托盘设置".into());
            }
            j.promoting = None;
        }
        let fold = fold_enabled(cfg);
        let banners = banners_enabled(cfg);
        if banners && !healthy {
            status
                .warnings
                .push("等待通知同步正常运行，暂不关闭横幅".into());
        }
        let mut prepare =
            |path: &str, field: &str, enabled: bool, saved: &mut BTreeMap<String, Original>| {
                if !enabled && saved.is_empty() {
                    return None;
                }
                match registry.open_subkey(path) {
                    Ok(root) => {
                        let p = plan(&root, field, cfg, enabled, saved);
                        Some((root, p))
                    }
                    Err(_) => {
                        status.warnings.push(
                            if field == PROMOTED {
                                "此系统的托盘设置不可访问"
                            } else {
                                "此系统的通知设置不可访问"
                            }
                            .into(),
                        );
                        None
                    }
                }
            };
        let tray = prepare(TRAY, PROMOTED, fold, &mut j.tray);
        let notifications = prepare(BANNERS, BANNER, banners && healthy, &mut j.banners);
        let edits = hooks_enabled
            .map(|enabled| {
                hooks::prepare(&self.home, &self.exe, enabled, &mut j.hooks, &mut status)
            })
            .unwrap_or_default();
        // One atomic write for the entire batch before changing any preference.
        if before != j {
            self.persist(&j)?;
        }
        let checkpoint = j.clone();
        if let Some((root, p)) = tray {
            apply(&root, PROMOTED, p, &mut j.tray, &mut status);
        }
        if let Some((root, p)) = notifications {
            apply(&root, BANNER, p, &mut j.banners, &mut status);
        }
        hooks::apply(edits, &mut j.hooks, &mut status);
        if j != checkpoint {
            self.persist(&j)?;
        }
        Ok(status)
    }
}

// Called by the uninstaller after the main process has closed. Limit
// cleanup to this installation, without modifying desktop preferences.
pub(super) fn uninstall_hooks() {
    let store = Store::local();
    let mut guard = guardian::Protection::default();
    if guard.claim(&store.file).is_err() {
        return;
    }
    let Ok(bytes) = std::fs::read(&store.file) else {
        return;
    };
    let Ok(mut journal) = serde_json::from_slice::<Journal>(&bytes) else {
        return;
    };
    let mut owned = journal.hooks.clone();
    owned.retain(|_, record| record.belongs_to(&store.exe));
    if owned.is_empty() {
        return;
    }
    let mut status = TakeoverStatus::default();
    let edits = hooks::prepare(&store.home, &store.exe, [false; 5], &mut owned, &mut status);
    hooks::apply(edits, &mut owned, &mut status);
    journal
        .hooks
        .retain(|name, entry| !entry.belongs_to(&store.exe) || owned.contains_key(name));
    if journal.hooks.is_empty() {
        super::coding::recovery::disable();
    }
    let _ = store.persist(&journal);
}

struct Runtime {
    store: Store,
    protection: guardian::Protection,
    stopped: bool,
    codex: hooks::CodexRegistration,
}

type State = Mutex<Runtime>;

impl Runtime {
    fn new(store: Store) -> Self {
        Self {
            store,
            protection: guardian::Protection::default(),
            stopped: false,
            codex: Default::default(),
        }
    }

    fn run(&mut self, registry: &RegKey, cfg: &OverlayConfig, healthy: bool) -> TakeoverStatus {
        if self.stopped {
            return TakeoverStatus::default();
        }
        let active = fold_enabled(cfg) || banners_enabled(cfg);
        if let Err(e) = self.protection.claim(&self.store.file) {
            tracing::warn!(?e, "cannot acquire island recovery lock");
            return TakeoverStatus {
                warnings: vec!["暂时无法独占灵动岛恢复记录，稍后重试".into()],
                ..Default::default()
            };
        }
        // Fail closed: if the helper cannot start, undo previous changes and
        // leave the requested configuration intact for the next sync.
        let mut warning = None;
        let disabled = OverlayConfig::default();
        let target = if active && !self.protection.ready() {
            match self.protection.arm(&self.store) {
                Ok(()) => cfg,
                Err(e) => {
                    tracing::warn!(?e, "cannot start island recovery helper");
                    warning = Some("崩溃保护启动失败，已暂停接管，稍后重试".to_owned());
                    &disabled
                }
            }
        } else {
            cfg
        };
        let mut status = if warning.is_some() {
            self.store
                .reconcile_with_hooks(registry, target, false, Some(hooks_enabled(cfg)))
        } else {
            self.store.reconcile(registry, target, healthy)
        }
        .unwrap_or_else(|_| TakeoverStatus {
            warnings: vec!["灵动岛恢复记录无法读取或保存，未完成接管或恢复".into()],
            ..Default::default()
        });
        self.codex
            .sync(&self.store.home, &self.store.exe, &mut status);
        if !active && status.warnings.is_empty() {
            self.protection.disarm();
        }
        status.warnings.extend(warning);
        status
    }

    fn stop(&mut self, registry: &RegKey) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if self.protection.claim(&self.store.file).is_ok()
            && self
                .store
                .restore_shell(registry)
                .is_ok_and(|s| s.warnings.is_empty())
        {
            self.protection.disarm();
        } else {
            tracing::warn!("island restore incomplete, keeping recovery journal");
        }
    }
}

pub(super) fn sync(app: &AppHandle) -> TakeoverStatus {
    let state = app.state::<State>();
    let mut runtime = state.lock();
    if runtime.stopped || crate::app::is_shutting_down() {
        return TakeoverStatus::default();
    }
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    runtime.run(
        &RegKey::predef(HKEY_CURRENT_USER),
        &cfg,
        notifications::healthy(),
    )
}

pub(crate) fn stop(app: &AppHandle) {
    if let Some(state) = app.try_state::<State>() {
        state.lock().stop(&RegKey::predef(HKEY_CURRENT_USER));
    }
}

pub(super) fn start(app: AppHandle) {
    let mut changes = app.state::<AppState>().config.subscribe();
    app.manage(Mutex::new(Runtime::new(Store::local())));
    tauri::async_runtime::spawn(async move {
        while !crate::app::is_shutting_down() {
            let handle = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || sync(&handle)).await;
            tokio::select! {
                _=changes.recv()=>{},
                _=tokio::time::sleep(Duration::from_secs(5))=>{},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    mod recovery;
    pub(super) use recovery::configure_helper;

    struct Sandbox {
        store: Store,
        root: RegKey,
        name: String,
    }
    impl Sandbox {
        fn new() -> Self {
            let id = format!("Sysora-Island-Test-{}", uuid::Uuid::new_v4());
            let name = format!(r"Software\{id}");
            let root = RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(&name)
                .unwrap()
                .0;
            let home = std::env::temp_dir().join(id);
            std::fs::create_dir(&home).unwrap();
            let store = Store {
                file: home.join("restore.json"),
                exe: home.join("test.exe"),
                home,
            };
            Self { store, root, name }
        }

        fn icon(&self, id: usize, exe: &str, value: Option<u32>) -> RegKey {
            let key = self.root.create_subkey(format!(r"{TRAY}\{id}")).unwrap().0;
            key.set_value("ExecutablePath", &format!(r"C:\Demo\{exe}"))
                .unwrap();
            if let Some(n) = value {
                key.set_value(PROMOTED, &n).unwrap();
            }
            key
        }
        fn sync(&self, cfg: &OverlayConfig, healthy: bool) -> TakeoverStatus {
            self.store.reconcile(&self.root, cfg, healthy).unwrap()
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            RegKey::predef(HKEY_CURRENT_USER)
                .delete_subkey_all(&self.name)
                .unwrap();
            std::fs::remove_dir_all(&self.store.home).unwrap();
        }
    }
    fn config() -> OverlayConfig {
        OverlayConfig {
            desktop: true,
            tray_pins: vec!["demo.exe".into()],
            ..Default::default()
        }
    }
    #[test]
    fn fold_matching_icons_only_then_restore_absent_and_explicit_values() {
        let s = Sandbox::new();
        let a = s.icon(1, "Demo.exe", Some(1));
        let b = s.icon(2, "demo.exe", None);
        let c = s.icon(3, "other.exe", Some(1));
        let d = s.icon(4, "demo.exe", Some(0));
        let mut cfg = config();
        for _ in 0..2 {
            let status = s.sync(&cfg, false);
            assert_eq!(status.folded, ["demo.exe"]);
            assert!(
                status.hidden.is_empty(),
                "folding alone cannot prove hiding"
            );
            for k in [&a, &b, &d] {
                assert_eq!(read(k, PROMOTED).unwrap(), Some(0));
            }
            assert_eq!(read(&c, PROMOTED).unwrap(), Some(1));
        }
        cfg.tray_pins.clear();
        s.sync(&cfg, false);
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
        assert_eq!(read(&b, PROMOTED).unwrap(), None);
        assert_eq!(read(&d, PROMOTED).unwrap(), Some(0));
        s.sync(&config(), false);
        s.sync(
            &OverlayConfig {
                desktop: false,
                ..config()
            },
            false,
        );
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
        assert_eq!(read(&b, PROMOTED).unwrap(), None);
    }

    #[test]
    fn keeping_one_pin_restores_only_its_records_and_survives_global_pause() {
        let s = Sandbox::new();
        let a = s.icon(1, "demo.exe", Some(1));
        let b = s.icon(2, "Demo.exe", None);
        let other = s.icon(3, "other.exe", Some(1));
        let mut cfg = config();
        cfg.tray_pins
            .extend(["other.exe".into(), "sysora.exe".into()]);
        assert_eq!(s.sync(&cfg, false).folded, ["demo.exe", "other.exe"]);
        cfg.keep_tray_icons.push("demo.exe".into());
        for _ in 0..2 {
            assert_eq!(s.sync(&cfg, false).folded, ["other.exe"]);
            assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
            assert_eq!(read(&b, PROMOTED).unwrap(), None);
            assert_eq!(read(&other, PROMOTED).unwrap(), Some(0));
        }
        cfg.fold_tray = false;
        s.sync(&cfg, false);
        assert_eq!(read(&other, PROMOTED).unwrap(), Some(1));
        cfg.fold_tray = true;
        assert_eq!(s.sync(&cfg, false).folded, ["other.exe"]);
        cfg.keep_tray_icons.push("other.exe".into());
        assert!(!fold_enabled(&cfg));
        assert!(s.sync(&cfg, false).folded.is_empty());
        assert_eq!(read(&other, PROMOTED).unwrap(), Some(1));
        cfg.keep_tray_icons.remove(0);
        assert_eq!(s.sync(&cfg, false).folded, ["demo.exe"]);
        assert_eq!(read(&other, PROMOTED).unwrap(), Some(1));
    }

    #[test]
    fn ignores_invalid_guids_and_reads_legacy_recovery_records() {
        let s = Sandbox::new();
        let a = s.icon(1, "demo.exe", Some(1));
        for raw in ["bad", "{00000000-0000-0000-0000-000000000000}"] {
            a.set_value("IconGuid", &raw).unwrap();
            assert!(icon_guid(&a).is_none());
            assert!(s.sync(&config(), false).hidden.is_empty());
        }
        let old: Original =
            serde_json::from_str(r#"{"owner":"demo.exe","value":1,"applied":true}"#).unwrap();
        assert!(old.hidden_guid.is_none());
        assert!(update_icon(&s.root, "1", &old, false));
    }

    #[test]
    #[ignore = "creates and restores a temporary Windows tray icon"]
    fn live_tray_hide_and_restore() {
        live_icon(true);
        live_icon(false);
    }

    fn live_icon(by_guid: bool) {
        use windows::core::w;
        use windows::Win32::UI::{
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE},
            WindowsAndMessaging::*,
        };
        let s = Sandbox::new();
        let owner = std::env::current_exe()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        let cfg = OverlayConfig {
            tray_pins: vec![owner.clone()],
            ..config()
        };
        let a = s.icon(1, &owner, Some(1));
        let guid = uuid::Uuid::new_v4();
        if by_guid {
            a.set_value("IconGuid", &guid.braced().to_string()).unwrap();
        } else {
            a.set_value("UID", &1u32).unwrap();
        }
        struct TestIcon(NOTIFYICONDATAW);
        impl Drop for TestIcon {
            fn drop(&mut self) {
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
                    let _ = DestroyWindow(self.0.hWnd);
                }
            }
        }
        let label = format!("Sysora-test-{}", guid);
        let mut tip = [0u16; 128];
        for (to, from) in tip.iter_mut().zip(label.encode_utf16()) {
            *to = from;
        }
        const CALLBACK: u32 = WM_APP + 21;
        let icon = TestIcon(NOTIFYICONDATAW {
            szTip: tip,
            uCallbackMessage: CALLBACK,
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!("Sysora test"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap(),
            uID: 1,
            guidItem: GUID::from_u128(guid.as_u128()),
            uFlags: NIF_TIP
                | NIF_MESSAGE
                | if by_guid {
                    NIF_GUID | NIF_ICON
                } else {
                    NIF_ICON
                },
            hIcon: unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap(),
            ..Default::default()
        });
        use std::sync::atomic::{AtomicBool, Ordering};
        use windows::Win32::{
            Foundation::{LRESULT, WPARAM},
            UI::Shell::{DefSubclassProc, SetWindowSubclass},
        };
        static CLICKED: AtomicBool = AtomicBool::new(false);
        static MENU: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn receive(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
            _: usize,
            _: usize,
        ) -> LRESULT {
            if msg == CALLBACK {
                eprintln!("tray callback id={} event={:#x}", wp.0, lp.0);
                if wp.0 == 1 && lp.0 as u32 == WM_LBUTTONUP {
                    CLICKED.store(true, Ordering::Relaxed);
                }
                if wp.0 == 1 && matches!(lp.0 as u32, WM_RBUTTONUP | WM_CONTEXTMENU) {
                    MENU.store(true, Ordering::Relaxed);
                }
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
        assert!(unsafe { SetWindowSubclass(icon.0.hWnd, Some(receive), 1, 0) }.as_bool());
        assert!(unsafe { Shell_NotifyIconW(NIM_ADD, &icon.0) }.as_bool());
        std::thread::sleep(Duration::from_millis(400));
        let target = if by_guid {
            TrayIcon::Guid(guid)
        } else {
            TrayIcon::Window(resolve_window(&process_snapshot(), &owner, 1).unwrap())
        };
        assert_eq!(icon_hidden(target), Some(false));
        for _ in 0..2 {
            assert_eq!(s.sync(&cfg, false).hidden, [owner.as_str()]);
            assert_eq!(icon_hidden(target), Some(true));
        }
        let root = s.root.open_subkey(TRAY).unwrap();
        for result in [false, true] {
            let mut called = false;
            assert_eq!(
                with_revealed_icon(&root, &s.store.file, &owner, || {
                    called = true;
                    assert_eq!(icon_hidden(target), Some(false));
                    assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
                    result
                }),
                result
            );
            assert!(called);
            assert_eq!(read(&a, PROMOTED).unwrap(), Some(0));
            assert_eq!(icon_hidden(target), Some(true));
        }
        assert!(!with_revealed_icon(
            &root,
            &s.store.file,
            "other.exe",
            || panic!("wrong owner")
        ));
        // Explorer cannot see the sandbox registry. For actual UIA clicks,
        // use only this test executable's own live registration, a private
        // journal and a guard that restores the previous (possibly absent) value.
        let live_root = RegKey::predef(HKEY_CURRENT_USER).open_subkey(TRAY).unwrap();
        let (live_name, live_key) = live_root
            .enum_keys()
            .flatten()
            .find_map(|name| {
                let key = live_root
                    .open_subkey_with_flags(&name, KEY_READ | KEY_SET_VALUE)
                    .ok()?;
                if tray_id(&key).as_deref() != Some(owner.as_str()) {
                    return None;
                }
                let matches_fixture = if by_guid {
                    icon_guid(&key) == Some(guid)
                } else {
                    icon_guid(&key).is_none() && read(&key, "UID").ok()? == Some(1)
                };
                matches_fixture.then_some((name, key))
            })
            .expect("missing temporary tray registration");
        struct FixturePreference(RegKey, Option<u32>);
        impl Drop for FixturePreference {
            fn drop(&mut self) {
                match self.1 {
                    Some(n) => self.0.set_value(PROMOTED, &n).unwrap(),
                    None => self.0.delete_value(PROMOTED).unwrap(),
                }
            }
        }
        let previous = read(&live_key, PROMOTED).unwrap();
        live_key.set_value(PROMOTED, &0u32).unwrap();
        let preference = FixturePreference(live_key, previous);
        let mut live_journal: Journal =
            serde_json::from_slice(&std::fs::read(&s.store.file).unwrap()).unwrap();
        let record = live_journal.tray.remove("1").unwrap();
        live_journal.tray.insert(live_name, record);
        let live_file = s.store.home.join("fixture.json");
        persist_journal(&live_file, &live_journal).unwrap();
        for menu in [false, true] {
            MENU.store(false, Ordering::Relaxed);
            CLICKED.store(false, Ordering::Relaxed);
            // Run UIA on a worker just like the app. Keep pumping both sent and
            // posted messages on the thread that owns the fixture tray window.
            let invoked = std::thread::scope(|scope| {
                let root = RegKey::predef(HKEY_CURRENT_USER).open_subkey(TRAY).unwrap();
                let file = &live_file;
                let owner = &owner;
                let label = &label;
                let worker = scope.spawn(move || {
                    with_revealed_icon(&root, file, owner, || {
                        tray_apps::invoke_test_icon(label, menu)
                    })
                });
                let mut message = MSG::default();
                loop {
                    unsafe {
                        while PeekMessageW(&mut message, icon.0.hWnd, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                    }
                    if worker.is_finished() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                worker.join().unwrap()
            });
            assert_eq!(icon_hidden(target), Some(true));
            assert_eq!(read(&preference.0, PROMOTED).unwrap(), Some(0));
            assert!(invoked, "dispatch failed (GUID={by_guid}, menu={menu})");
            assert_eq!(
                MENU.load(Ordering::Relaxed),
                menu,
                "menu callback (GUID={by_guid})"
            );
            assert_eq!(
                CLICKED.load(Ordering::Relaxed),
                !menu,
                "left-click callback (GUID={by_guid})"
            );
        }
        drop(preference);
        let kept = OverlayConfig {
            keep_tray_icons: vec![owner.clone()],
            ..cfg.clone()
        };
        assert!(s.sync(&kept, false).folded.is_empty());
        assert_eq!(icon_hidden(target), Some(false));
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
        assert_eq!(s.sync(&cfg, false).hidden, [owner.as_str()]);
        assert_eq!(icon_hidden(target), Some(true));
        assert!(set_hidden(target, false));
        assert_eq!(s.sync(&cfg, false).hidden, [owner.as_str()]);
        s.sync(&OverlayConfig::default(), false);
        assert_eq!(icon_hidden(target), Some(false));
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
        assert!(set_hidden(target, true));
        assert!(s.sync(&cfg, false).hidden.is_empty());
        assert!(!with_revealed_icon(
            &root,
            &s.store.file,
            &owner,
            || panic!("app-hidden icon")
        ));
        s.sync(&OverlayConfig::default(), false);
        assert_eq!(
            icon_hidden(target),
            Some(true),
            "do not show an app-hidden icon"
        );
    }

    #[test]
    fn interrupted_tray_promotion_recovers_before_sync_and_unpin() {
        let s = Sandbox::new();
        let a = s.icon(1, "demo.exe", Some(0));
        let other = s.icon(2, "demo.exe", Some(0));
        s.sync(&config(), false);
        for cfg in [config(), OverlayConfig::default()] {
            let mut journal: Journal =
                serde_json::from_slice(&std::fs::read(&s.store.file).unwrap()).unwrap();
            journal.promoting = Some("1".to_owned());
            s.store.persist(&journal).unwrap();
            a.set_value(PROMOTED, &1u32).unwrap();
            other.set_value(PROMOTED, &1u32).unwrap();
            s.sync(&cfg, false);
            assert_eq!(read(&a, PROMOTED).unwrap(), Some(0));
            assert_eq!(read(&other, PROMOTED).unwrap(), Some(1));
            let after: Journal =
                serde_json::from_slice(&std::fs::read(&s.store.file).unwrap()).unwrap();
            assert!(after.promoting.is_none());
        }
    }

    #[test]
    fn leaves_manual_overrides_and_retries_interrupted_writes() {
        let s = Sandbox::new();
        let a = s.icon(1, "demo.exe", None);
        let b = s.icon(2, "demo.exe", Some(0));
        let mut journal = Journal::default();
        journal.tray.insert(
            "1".into(),
            Original {
                owner: "demo.exe".into(),
                value: None,
                applied: false,
                hidden_guid: None,
                hidden_window: None,
            },
        );
        s.store.persist(&journal).unwrap();
        s.sync(&config(), false);
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(0));
        for k in [&a, &b] {
            k.set_value(PROMOTED, &1u32).unwrap();
        }
        let status = s.sync(&config(), false);
        assert!(status.folded.is_empty());
        assert!(!status.warnings.is_empty());
        s.sync(&OverlayConfig::default(), false);
        for k in [&a, &b] {
            assert_eq!(read(k, PROMOTED).unwrap(), Some(1));
        }
    }
    #[test]
    fn only_manage_banners_while_sync_is_healthy() {
        let s = Sandbox::new();
        let make = |name: &str| {
            s.root
                .create_subkey(format!(r"{BANNERS}\{name}"))
                .unwrap()
                .0
        };
        let a = make("one");
        let b = make("two");
        let c = make("three");
        let d = make("four");
        let e = make("five");
        b.set_value(BANNER, &1u32).unwrap();
        c.set_value("ShowInActionCenter", &0u32).unwrap();
        d.set_value("Enabled", &0u32).unwrap();
        e.set_value(BANNER, &0u32).unwrap();
        let mut cfg = OverlayConfig {
            desktop: true,
            windows_notifications: true,
            ..Default::default()
        };
        assert_eq!(s.sync(&cfg, true).banners, 0);
        cfg.manage_banners = true;
        assert_eq!(s.sync(&cfg, false).banners, 0);
        for healthy in [false, true] {
            assert_eq!(s.sync(&cfg, true).banners, 3);
            for k in [&a, &b, &e] {
                assert_eq!(read(k, BANNER).unwrap(), Some(0));
            }
            for k in [&c, &d] {
                assert_eq!(read(k, BANNER).unwrap(), None);
            }
            if healthy {
                s.sync(&OverlayConfig::default(), true);
            } else {
                s.sync(&cfg, false);
            }
            assert_eq!(read(&a, BANNER).unwrap(), None);
            assert_eq!(read(&b, BANNER).unwrap(), Some(1));
            assert_eq!(read(&e, BANNER).unwrap(), Some(0));
        }
    }

    #[test]
    fn broken_journal_prevents_changes() {
        let mut s = Sandbox::new();
        let a = s.icon(1, "Demo.exe", Some(1));
        std::fs::write(&s.store.file, "{").unwrap();
        assert!(s.store.reconcile(&s.root, &config(), false).is_err());
        s.store.file = s.store.home.join("invalid?.json");
        assert!(s.store.reconcile(&s.root, &config(), false).is_err());
        assert_eq!(read(&a, PROMOTED).unwrap(), Some(1));
    }
}
